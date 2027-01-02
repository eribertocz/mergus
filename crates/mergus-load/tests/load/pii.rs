//! MG-REQ-1031: PII decisions are applied during extraction, from the first load, so that
//! blocked and pseudonymized values never reach raw. The source is a real DuckDB in memory,
//! and the store is a storage adapter in memory.

use crate::raw::memory;

use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_adapter::VersionRef;
use mergus_load::{LoadError, LoadOutcome, Stores, TableLoad, load_table};
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, LoadedExtension,
    PortError, SqlText, SqlValue, Timestamp,
};
use mergus_project::{ConfigFile, Source};
use mergus_security::{NormalForm, PiiKey, SecretString};
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, declared_tables};
use serde_json::{Value, json};

use memory::Memory;

use crate::work::{Dies, Work};

/// A key of 32 bytes.
pub const KEY: &str = "0123456789abcdef0123456789abcdef";

/// A connection that records every statement sent to the source.
struct Recording {
    inner: Box<dyn DatabaseConnection>,
    sent: Arc<Mutex<Vec<String>>>,
}

#[cfg(test)]
impl DatabaseConnection for Recording {
    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.sent.lock().unwrap().push(sql.to_string());
        self.inner.execute(sql, params)
    }
    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.sent.lock().unwrap().push(sql.to_string());
        self.inner.query_arrow(sql, params)
    }
    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }
    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &mergus_ports::DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog, access)
    }
    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }
    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}

#[cfg(test)]
/// The source `erp` declaring `customers`, keyed by `id`, with the decisions `pii`.
pub fn source(pii: Value) -> Source {
    let value = json!({
        "kind": "database",
        "engine": "duckdb",
        "tables": { "customers": { "key": "id" } },
        "pii": pii,
    });
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "code/sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

#[cfg(test)]
/// The table `customers`, three rows, attached as `erp` to a real DuckDB in memory after
/// `changes` ran on it, with the statements sent to it.
fn attached(changes: &[&str]) -> (AttachedSource, Arc<Mutex<Vec<String>>>) {
    let cache = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mergus-pii-cache");
    let database = RealDatabase::new(&cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let setup = [
        "ATTACH ':memory:' AS erp",
        "CREATE TABLE erp.customers (id BIGINT, email VARCHAR, phone VARCHAR, notes VARCHAR, \
         tax_id VARCHAR, joined DATE, city VARCHAR)",
        "INSERT INTO erp.customers VALUES \
         (1, ' Ana@Example.COM ', '+34 612 345 678', 'vip', '12.345.678-Z', DATE '2026-01-31', \
          'Lima'), \
         (2, NULL, '555-123-4567', NULL, NULL, NULL, 'Cusco'), \
         (3, 'bob@example.com', NULL, 'new', '87654321', DATE '2025-12-01', 'Quito')",
    ];
    for sql in setup.iter().chain(changes) {
        connection.execute(&SqlText::external(*sql), &[]).unwrap();
    }
    let sent = Arc::new(Mutex::new(Vec::new()));
    let recording = Recording {
        inner: connection,
        sent: Arc::clone(&sent),
    };
    let attached = AttachedSource {
        connection: Box::new(recording),
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.2".to_owned(),
        },
    };
    (attached, sent)
}

#[cfg(test)]
/// Raw and ops in memory, kept across loads.
#[derive(Default)]
pub struct World {
    pub store: Memory,
    pub work: Work,
}

#[cfg(test)]
impl World {
    /// Loads `customers` of `source` with `key`, from the source after `changes`, by chunks of
    /// `chunk` rows when given; the process dies after `crash` parts when given.
    pub fn load(
        &mut self,
        source: &Source,
        key: Option<&PiiKey>,
        changes: &[&str],
        (chunk, crash): (Option<u32>, Option<usize>),
    ) -> (Result<LoadOutcome, LoadError>, Vec<String>) {
        let (mut attached, sent) = attached(changes);
        let table = declared_tables(source).remove(0);
        // Each load an hour after the one before.
        let hours = i128::try_from(self.store.commits()).unwrap();
        let at = Timestamp::from_unix_nanos(hours * 3_600_000_000_000);
        let clock = SimClock::new(7, at, ClockFaults::default());
        let random = SimRandom::new(7);
        let version = |commits: usize| (commits > 0).then(|| VersionRef::new(commits.to_string()));
        let load = TableLoad {
            source,
            table: &table,
            chunk_rows: chunk.and_then(NonZeroU32::new),
            version: version(self.store.commits()),
            pii_key: key,
        };
        self.store.crash = self.work.start(crash.map(Dies::AfterParts));
        let mut stores = Stores {
            store: &mut self.store,
            clock: &clock,
            random: &random,
            cancel: None,
            witness: None,
            parts: self.work.parts(),
        };
        let outcome = load_table(&mut stores, &mut attached, &load);
        self.store.crash = None;
        let sent = sent.lock().unwrap().clone();
        (outcome, sent)
    }

    /// The current rows of `customers` in raw.
    pub fn current(&self) -> RecordBatch {
        self.store.latest("raw.customers")
    }
}

#[cfg(test)]
/// The values of column `name` of `batch` as text, NULL as `None`, by `id`.
pub fn column(batch: &RecordBatch, name: &str) -> Vec<Option<String>> {
    let ids = cast(batch.column_by_name("id").unwrap(), &DataType::Int64).unwrap();
    let ids = ids.as_primitive::<arrow::datatypes::Int64Type>();
    let values = cast(
        batch
            .column_by_name(name)
            .unwrap_or_else(|| panic!("no column `{name}`")),
        &DataType::Utf8,
    )
    .unwrap();
    let values = values.as_string::<i32>();
    let mut rows: Vec<(i64, Option<String>)> = (0..batch.num_rows())
        .map(|row| {
            let value = (!values.is_null(row)).then(|| values.value(row).to_owned());
            (ids.value(row), value)
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, value)| value).collect()
}

#[cfg(test)]
/// The decisions of the tests: one of each kind.
fn decided() -> Source {
    source(json!({
        "customers.email": "pseudonymize",
        "customers.phone": "block",
        "customers.notes": { "allow": true, "reason": "support notes" },
        "customers.tax_id": { "pseudonymize": "digits" },
        "customers.joined": { "pseudonymize": "text" },
        "customers.city": { "none": true, "reason": "a city is not a person" },
    }))
}

#[test]
fn mg_req_1031_pii_applied_before_raw() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    let mut world = World::default();
    let (outcome, sent) = world.load(&decided(), Some(&key), &[], (None, None));
    outcome.unwrap();
    decisions_reach_raw(&key, &world.store, &sent);
    same_pseudonyms_in_every_load(&key, &world.current());
    missing_column_stops_the_table(&key);
    column_of_the_last_load_gone(&key);
    no_key_reads_nothing();
}

#[cfg(test)]
/// MG-REQ-1031.3 and MG-REQ-1033: what raw holds after the load of [`decided`], and what
/// the source was sent.
fn decisions_reach_raw(key: &PiiKey, raw: &Memory, sent: &[String]) {
    // MG-REQ-1031.3: a blocked column never leaves the source and is absent from raw.
    assert!(sent.iter().all(|sql| !sql.contains("phone")), "{sent:?}");
    let pseudonym = |form, value| key.pseudonym(form, Some(value));
    for table in ["raw.customers", "raw.customers__changes"] {
        let rows = raw.latest(table);
        assert!(rows.column_by_name("phone").is_none(), "{table}");
        // MG-REQ-1033.2: the short form hashes the value exactly as cast; `digits` and
        // `text` normalize; DuckDB writes the `DATE` as text.
        assert_eq!(
            column(&rows, "email"),
            [
                pseudonym(None, " Ana@Example.COM "),
                None,
                pseudonym(None, "bob@example.com")
            ],
            "{table}"
        );
        assert_eq!(
            column(&rows, "tax_id"),
            [
                pseudonym(Some(NormalForm::Digits), "12345678"),
                None,
                pseudonym(Some(NormalForm::Digits), "87654321")
            ]
        );
        assert_eq!(
            column(&rows, "joined")[0],
            pseudonym(Some(NormalForm::Text), "2026-01-31")
        );
        assert_eq!(
            rows.schema().field_with_name("joined").unwrap().data_type(),
            &DataType::Utf8
        );
        // `allow` and `none` pass unchanged.
        assert_eq!(
            column(&rows, "notes"),
            [Some("vip".to_owned()), None, Some("new".to_owned())]
        );
        assert_eq!(column(&rows, "city")[1], Some("Cusco".to_owned()));
    }
}

#[cfg(test)]
/// MG-REQ-1033: a second load, a load by chunks and a resumed load give the pseudonyms of
/// `expected`, the current rows of the first load.
fn same_pseudonyms_in_every_load(key: &PiiKey, expected: &RecordBatch) {
    let source = decided();
    let names = ["email", "tax_id", "joined"];
    // A second load, after a row changed, appends it with the same pseudonyms.
    let mut world = World::default();
    world.load(&source, Some(key), &[], (None, None)).0.unwrap();
    let changed = ["UPDATE erp.customers SET notes = 'gold' WHERE id = 1"];
    world
        .load(&source, Some(key), &changed, (None, None))
        .0
        .unwrap();
    let history = world.store.latest("raw.customers__changes");
    assert_eq!(history.num_rows(), 4);
    for name in names {
        assert_eq!(
            column(&world.current(), name),
            column(expected, name),
            "{name}"
        );
    }
    // A load of one row per chunk.
    let mut world = World::default();
    world
        .load(&source, Some(key), &[], (Some(1), None))
        .0
        .unwrap();
    for name in names {
        assert_eq!(
            column(&world.current(), name),
            column(expected, name),
            "{name}"
        );
    }
    // A load that crashed after its first chunk, then resumed.
    let mut world = World::default();
    let (crashed, _) = world.load(&source, Some(key), &[], (Some(1), Some(1)));
    assert!(crashed.is_err());
    let resumed = world
        .load(&source, Some(key), &[], (Some(1), None))
        .0
        .unwrap();
    assert!(resumed.resumed);
    for name in names {
        assert_eq!(
            column(&world.current(), name),
            column(expected, name),
            "{name}"
        );
    }
}

#[cfg(test)]
/// MG-REQ-1031.1: a key naming a column the table does not have stops that table with
/// `MG-1005`, naming the table and the column; nothing reaches raw.
fn missing_column_stops_the_table(key: &PiiKey) {
    let missing = source(json!({ "customers.mobile": "block" }));
    let mut world = World::default();
    let (outcome, _) = world.load(&missing, Some(key), &[], (None, None));
    let error = outcome.unwrap_err();
    assert_eq!(error.code(), Some("MG-1005"));
    let message = error.to_string();
    assert!(
        message.contains("customers") && message.contains("mobile"),
        "{message}"
    );
    assert_eq!(world.store.failed_loads(), ["MG-1005"]);
}

#[cfg(test)]
/// MG-REQ-1031.1: a decided column of the last load that is now missing is a breaking change,
/// `MG-0405`, with its DuckDB type (MG-REQ-0407.2).
fn column_of_the_last_load_gone(key: &PiiKey) {
    let source = decided();
    let mut world = World::default();
    world.load(&source, Some(key), &[], (None, None)).0.unwrap();
    let dropped = ["ALTER TABLE erp.customers DROP COLUMN city"];
    let (outcome, _) = world.load(&source, Some(key), &dropped, (None, None));
    let error = outcome.unwrap_err();
    assert_eq!(error.code(), Some("MG-0405"));
    let message = error.to_string();
    assert!(
        message.contains("city") && message.contains("VARCHAR"),
        "{message}"
    );
}

#[cfg(test)]
/// MG-REQ-1033.1: a pseudonymize decision without the key reads nothing.
fn no_key_reads_nothing() {
    let mut world = World::default();
    let (outcome, sent) = world.load(&decided(), None, &[], (None, None));
    assert_eq!(outcome.unwrap_err().code(), Some("MG-1003"));
    assert!(sent.is_empty(), "{sent:?}");
    // The mark of the load that failed, and no row.
    assert_eq!(world.store.commits(), 1);
}
