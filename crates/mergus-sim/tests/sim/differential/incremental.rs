//! Incremental loads by periods against a full rebuild: a source table changes period after
//! period and is loaded incrementally after each; a second store loads only its final
//! state, in one load. Both current tables must hold the same rows.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use arrow::array::RecordBatch;
use mergus_adapter::StorageAdapter;
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_load::{PartFiles, Stores, TableLoad, load_table};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, FileSystem, SqlValue, Timestamp, sql,
};
use mergus_project::{ConfigFile, Source, toml_to_json};
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use mergus_source::{DeclaredTable, attach_duckdb_file, declared_tables};

use crate::differential::draw::Draw;
use crate::differential::real::{Real, scratch};
use crate::differential::rows::{Rows, same_result};

/// The source, keyed and incremental on `updated_at`; rows are never deleted.
const SOURCE: &str = r#"kind = "database"
engine = "duckdb"

[tables.sales]
key = "sale_id"
incremental = "updated_at"
deletes = "none"
"#;

/// 2026-01-01T00:00:00Z, in microseconds since the epoch.
const DAY_ONE: i64 = 1_767_225_600_000_000;
/// One hour, in microseconds.
const HOUR: i64 = 3_600_000_000;
/// The hours of one period.
const PERIOD: i64 = 10;
/// The metadata columns that name a load: they differ between the two stores by design.
const LOAD_COLUMNS: [&str; 2] = ["_load_id", "_extracted_at"];

/// One row of the source: `sale_id`, `amount` and `updated_at` in hours after [`DAY_ONE`].
type Row = (i64, i64, i64);

/// Loads the periods drawn from `seed` both ways and compares the current tables.
pub fn agree(real: &Real, seed: u64) {
    let dir = scratch("incremental");
    let source = source();
    let table = declared_tables(&source).remove(0);
    let draw = Draw::new(seed, 3);
    let chunk = draw
        .chance(50)
        .then(|| NonZeroU32::new(u32::try_from(draw.between(1, 5)).unwrap()).unwrap());
    let Some(mut incremental) = Loaded::open(real, &dir.join("incremental"), seed) else {
        return;
    };
    let file = dir.join("erp.duckdb");
    let mut rows: BTreeMap<i64, Row> = BTreeMap::new();
    for period in 0..i64::try_from(draw.between(2, 4)).unwrap() {
        change(&draw, period, &mut rows);
        store(&real.database, &file, &rows);
        incremental.load(real, &file, &source, &table, chunk);
    }
    let Some(mut full) = Loaded::open(real, &dir.join("full"), seed) else {
        return;
    };
    full.load(real, &file, &source, &table, chunk);
    let pair = "incremental by periods / full rebuild";
    same_result(pair, seed, false, incremental.current(), full.current());
}

/// The source `erp`, as `mergus-project` reads `code/sources/erp.toml`.
fn source() -> Source {
    let path = "code/sources/erp.toml";
    let value = toml_to_json(path, SOURCE).unwrap();
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: path.to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

/// The changes of `period`: new rows, at least one in the first period, and new amounts of
/// some earlier rows, each at an hour of the period or, sometimes, at the latest hour of the
/// earlier periods, the watermark itself.
fn change(draw: &Draw, period: i64, rows: &mut BTreeMap<i64, Row>) {
    let watermark = rows.values().map(|row| row.2).max();
    let hour = |draw: &Draw| match watermark {
        Some(watermark) if draw.chance(15) => watermark,
        _ => period * PERIOD + i64::try_from(draw.between(0, 9)).unwrap(),
    };
    let amount = |draw: &Draw| i64::try_from(draw.between(0, 1_000)).unwrap();
    for row in rows.values_mut() {
        if draw.chance(30) {
            *row = (row.0, amount(draw), hour(draw));
        }
    }
    let next = rows.keys().next_back().map_or(1, |last| last + 1);
    // The first period adds a row at least, so that the current table exists.
    let added = draw.between(u64::from(rows.is_empty()), 6);
    for id in next..next + i64::try_from(added).unwrap() {
        rows.insert(id, (id, amount(draw), hour(draw)));
    }
}

/// Writes `rows` to the table `sales` of the DuckDB file at `file`, then closes it.
fn store(database: &dyn Database, file: &Path, rows: &BTreeMap<i64, Row>) {
    let mut session = database
        .connect(&DatabaseLocation::File(file.to_path_buf()))
        .unwrap();
    session
        .execute(
            &sql!(
                "CREATE TABLE IF NOT EXISTS sales \
             (sale_id BIGINT PRIMARY KEY, amount BIGINT, updated_at TIMESTAMP)"
            ),
            &[],
        )
        .unwrap();
    for (id, amount, hour) in rows.values() {
        let at = DAY_ONE + hour * HOUR;
        let params = [
            SqlValue::Integer(*id),
            SqlValue::Integer(*amount),
            SqlValue::Integer(at),
        ];
        session
            .execute(
                &sql!("INSERT OR REPLACE INTO sales VALUES (?, ?, make_timestamp(?))"),
                &params,
            )
            .unwrap();
    }
}

/// The store of one world, on real DuckLake, and its clock.
struct Loaded {
    store: DuckLakeAdapter,
    /// Where its loads keep what they read until it is in the store.
    parts: PathBuf,
    clock: SimClock,
    random: SimRandom,
}

impl Loaded {
    /// A new, empty store under `dir`. `None` when DuckLake is unavailable and `CI` is unset.
    fn open(real: &Real, dir: &Path, seed: u64) -> Option<Self> {
        RealFileSystem.create_dir_all(dir).unwrap();
        let catalog = DuckLakeCatalog {
            alias: "store".to_owned(),
            metadata: dir.join("catalog.ducklake").display().to_string(),
            data_path: dir.join("data").display().to_string(),
            encrypted: true,
            writer: None,
        };
        let start = Timestamp::from_unix_nanos(i128::from(DAY_ONE + 100 * HOUR) * 1_000);
        Some(Self {
            parts: dir.join("work").join("loads"),
            store: crate::differential::pinned::open(real, &catalog)?,
            clock: SimClock::new(seed, start, ClockFaults::default()),
            random: SimRandom::new(seed),
        })
    }

    /// Loads `table` from the DuckDB file `file`, attached for this load only.
    fn load(
        &mut self,
        real: &Real,
        file: &Path,
        source: &Source,
        table: &DeclaredTable,
        chunk: Option<NonZeroU32>,
    ) {
        let mut attached = attach_duckdb_file(&real.database, &source.name, file).unwrap();
        let load = TableLoad {
            source,
            table,
            chunk_rows: chunk,
            version: self.store.latest().unwrap(),
            pii_key: None,
        };
        let mut stores = Stores {
            store: &mut self.store,
            clock: &self.clock,
            random: &self.random,
            cancel: None,
            witness: None,
            parts: PartFiles {
                files: &RealFileSystem,
                folder: &self.parts,
            },
        };
        load_table(&mut stores, &mut attached, &load).unwrap();
        self.clock.advance(Duration::from_secs(60));
    }

    /// The rows of the current table, without the columns that name the load.
    fn current(&self) -> Rows {
        let version = self.store.latest().unwrap().unwrap();
        let batches: Vec<RecordBatch> = self
            .store
            .read_at("raw.sales", &version)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let kept: Vec<RecordBatch> = batches
            .iter()
            .map(|batch| {
                let schema = batch.schema();
                let indices: Vec<usize> = (0..schema.fields().len())
                    .filter(|&index| !LOAD_COLUMNS.contains(&schema.field(index).name().as_str()))
                    .collect();
                batch.project(&indices).unwrap()
            })
            .collect();
        let schema = kept.first().unwrap().schema();
        Rows::of(&schema, &kept)
    }
}
