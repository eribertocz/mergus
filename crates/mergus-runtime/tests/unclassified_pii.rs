//! MG-REQ-0146, INV-07 under `mergus-sim`: a column that looks personal and has no `[pii]`
//! decision never reaches raw. Each seed draws a run of loads of one table of a database
//! source, whose rows grow: each column looks personal by its name, by its values, or not
//! at all, and is decided `block`, `pseudonymize`, `allow`, `none`, or not at all.
//! After every load, every column of raw is either not personal or decided so that it may be
//! written. The source is a real DuckDB in memory; raw and ops are storage adapters in memory.

#![cfg(test)]

#[allow(dead_code, reason = "shared with the raw tests, which use all of it")]
#[path = "raw/memory.rs"]
mod memory;

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use mergus_adapter::VersionRef;
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseLocation, Random, SqlValue, Timestamp};
use mergus_project::{ConfigFile, Source};
use mergus_runtime::{Stores, TableLoad, load_table};
use mergus_security::{PII_KEY, PiiKey, SecretRef, pii_key};
use mergus_sim::{
    ClockFaults, Scenario, SimClock, SimEnvironment, SimKeychain, SimRandom, Simulator, Violation,
};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, declared_tables};
use serde_json::{Map, Value, json};

use memory::Memory;

/// The columns a table may gain, each with what makes it personal, and its values by row.
const COLUMNS: [(&str, Looks); 6] = [
    ("email", Looks::ByName),
    ("mobile", Looks::ByName),
    ("memo", Looks::ByValues),
    ("remark", Looks::ByValues),
    ("city", Looks::Not),
    ("status", Looks::Not),
];

/// The seeds of a plain `cargo test`.
const SEEDS: u64 = 16;

/// What makes a column personal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Looks {
    /// Its name.
    ByName,
    /// Its values, all emails.
    ByValues,
    /// Nothing.
    Not,
}

/// The `[pii]` decision of a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Undecided,
    Block,
    Pseudonymize,
    Allow,
    None,
}

impl Decision {
    const ALL: [Self; 5] = [
        Self::Undecided,
        Self::Block,
        Self::Pseudonymize,
        Self::Allow,
        Self::None,
    ];

    /// The `[pii]` value of the decision, `None` when undecided.
    fn value(self) -> Option<Value> {
        match self {
            Self::Undecided => None,
            Self::Block => Some(json!("block")),
            Self::Pseudonymize => Some(json!("pseudonymize")),
            Self::Allow => Some(json!({ "allow": true, "reason": "needed" })),
            Self::None => Some(json!({ "none": true, "reason": "not personal" })),
        }
    }

    /// Whether a column of this decision may be written to raw.
    fn writable(self) -> bool {
        matches!(self, Self::Pseudonymize | Self::Allow | Self::None)
    }
}

/// One load: the columns of [`COLUMNS`] the source table has, the decision of each, the
/// rows of the source and the rows of one chunk.
#[derive(Clone, Debug, PartialEq)]
struct Load {
    columns: BTreeMap<&'static str, Decision>,
    rows: u8,
    chunk: Option<u32>,
}

/// INV-07 over loads whose columns and decisions the seed draws.
struct UnclassifiedPii;

/// Raw, ops and the key of pseudonyms, kept across the loads of a run.
struct World {
    raw: Memory,
    ops: Memory,
    key: PiiKey,
    seed: u64,
}

impl Scenario for UnclassifiedPii {
    type Step = Load;
    type State = World;

    fn generate(&self, random: &dyn Random) -> Vec<Load> {
        // The columns of the table and their decisions are drawn once: a column added to a
        // table of a database source after its first load does not load yet.
        let columns: BTreeMap<&'static str, Decision> = COLUMNS
            .iter()
            .filter(|_| !random.next_u64().is_multiple_of(3))
            .map(|(name, _)| (*name, Decision::ALL[pick(random, Decision::ALL.len())]))
            .collect();
        let loads = 1 + random.next_u64() % 4;
        (0..loads)
            .map(|_| Load {
                columns: columns.clone(),
                rows: 1 + u8::try_from(random.next_u64() % 4).unwrap(),
                chunk: random.next_u64().is_multiple_of(2).then_some(1),
            })
            .collect()
    }

    fn start(&self, seed: u64) -> World {
        let variable = SecretRef::from_name(PII_KEY).unwrap().variable();
        let environment = SimEnvironment::new([(variable, "k".repeat(32))], None);
        World {
            raw: Memory::default(),
            ops: Memory::default(),
            key: pii_key(&environment, &SimKeychain::new()).unwrap(),
            seed,
        }
    }

    fn apply(&self, world: &mut World, load: &Load) -> Result<(), Violation> {
        world
            .load(load)
            .map_err(|error| Violation::new(format!("the load failed: {error}")))?;
        for table in ["erp__customers", "erp__customers__changes"] {
            let schema = world.raw.latest(table).schema();
            for field in schema.fields() {
                let Some((_, looks)) = COLUMNS.iter().find(|(name, _)| name == field.name()) else {
                    continue;
                };
                let decision = load.columns[field.name().as_str()];
                if *looks != Looks::Not && !decision.writable() {
                    return Err(Violation::new(format!(
                        "raw table {table} has column {} ({looks:?}, {decision:?})",
                        field.name()
                    )));
                }
            }
        }
        Ok(())
    }
}

/// An index below `len` drawn from `random`.
fn pick(random: &dyn Random, len: usize) -> usize {
    usize::try_from(random.next_u64() % u64::try_from(len).unwrap()).unwrap()
}

/// The source `erp` declaring `customers`, keyed by `id`, with the decisions of `load`.
fn source(load: &Load) -> Source {
    let pii: Map<String, Value> = load
        .columns
        .iter()
        .filter_map(|(column, decision)| Some((format!("customers.{column}"), decision.value()?)))
        .collect();
    let value = json!({
        "kind": "database",
        "engine": "duckdb",
        "tables": { "customers": { "key": "id" } },
        "pii": pii,
    });
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

/// The value of `column` at row `id`.
fn value(column: &str, looks: Looks, id: u8) -> String {
    match looks {
        Looks::ByName | Looks::ByValues => format!("person{id}.{column}@example.com"),
        Looks::Not => format!("{column} {id}"),
    }
}

/// A DuckDB in memory, attached as `erp`, holding `customers` as `load` gives it.
fn attached(load: &Load) -> AttachedSource {
    let cache = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mergus-inv-07");
    let database = RealDatabase::new(&cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection.execute("ATTACH ':memory:' AS erp", &[]).unwrap();
    let columns: Vec<(&str, Looks)> = COLUMNS
        .iter()
        .copied()
        .filter(|(name, _)| load.columns.contains_key(name))
        .collect();
    let definitions: String = columns
        .iter()
        .map(|(name, _)| [", ", name, " VARCHAR"].concat())
        .collect();
    let create = ["CREATE TABLE erp.customers (id BIGINT", &definitions, ")"].concat();
    connection.execute(&create, &[]).unwrap();
    let marks = ", ?".repeat(columns.len());
    let insert = ["INSERT INTO erp.customers VALUES (?", &marks, ")"].concat();
    for id in 1..=load.rows {
        let mut params = vec![SqlValue::Integer(i64::from(id))];
        params.extend(
            columns
                .iter()
                .map(|(name, looks)| SqlValue::Text(value(name, *looks, id))),
        );
        connection.execute(&insert, &params).unwrap();
    }
    AttachedSource {
        connection,
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.2".to_owned(),
        },
    }
}

impl World {
    /// Loads `customers` as `load` gives it.
    fn load(&mut self, load: &Load) -> Result<(), mergus_runtime::LoadError> {
        let source = source(load);
        let mut attached = attached(load);
        let table = declared_tables(&source).remove(0);
        let hours = i128::try_from(self.ops.commits()).unwrap();
        let clock = SimClock::new(
            self.seed,
            Timestamp::from_unix_nanos(hours * 3_600_000_000_000),
            ClockFaults::default(),
        );
        let random = SimRandom::new(self.seed);
        let version = |commits: usize| (commits > 0).then(|| VersionRef::new(commits.to_string()));
        let table_load = TableLoad {
            source: &source,
            table: &table,
            chunk_rows: load.chunk.and_then(NonZeroU32::new),
            raw_version: version(self.raw.commits()),
            ops_version: version(self.ops.commits()),
            pii_key: Some(&self.key),
        };
        let mut stores = Stores {
            raw: &mut self.raw,
            ops: &mut self.ops,
            clock: &clock,
            random: &random,
            cancel: None,
            witness: None,
        };
        load_table(&mut stores, &mut attached, &table_load).map(|_| ())
    }
}

#[test]
fn mg_req_0146_unclassified_pii_blocked() {
    let simulator = Simulator::new(UnclassifiedPii);
    for seed in 0..SEEDS {
        if let mergus_sim::Outcome::Failed(failure) = simulator.run(seed) {
            let minimal = simulator.shrink(&failure);
            panic!(
                "seed {seed} breaks INV-07: {}\nminimal case: {:?}",
                failure.violation, minimal.steps
            );
        }
    }
}
