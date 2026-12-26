//! MG-REQ-0465: no change is lost while a load reads. The source is a real DuckDB, changed
//! between the loads and between the chunks of one.

#![cfg(test)]

use std::sync::{Arc, Mutex};

use arrow::array::RecordBatch;
use mergus_adapter::{StorageAdapter, WriteMode};
use mergus_load::LoadOutcome;
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, LoadedExtension,
    PortError, ResultColumn, SqlText, SqlValue, sql,
};
use mergus_project::Source;
use mergus_source::{AttachedSource, DatabaseEngine, DeclaredTable, EngineIdentity};
use serde_json::json;

use super::fixture::{declared, source};
use super::world::{World, texts, versions};

/// The rows of a chunk: `sales` holds 6, so a load has 3 chunks of rows.
const CHUNK: Option<u32> = Some(2);

mod compare;

/// Statements the source runs before its chunk read of a number, from 0.
type Meanwhile = Arc<Mutex<Option<(usize, String)>>>;

/// A DuckDB connection whose rows change between two chunk reads.
struct Changing {
    inner: Box<dyn DatabaseConnection>,
    meanwhile: Meanwhile,
    chunks: usize,
}

impl DatabaseConnection for Changing {
    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        if sql.as_str().contains("LIMIT") {
            let mut meanwhile = self.meanwhile.lock().unwrap();
            if let Some((_, change)) = meanwhile.take_if(|(at, _)| *at == self.chunks) {
                self.inner.execute(&SqlText::external(change), &[])?;
            }
            self.chunks += 1;
        }
        self.inner.query_arrow(sql, params)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.inner.describe(sql, params)
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        self.inner.create_empty_table(schema, table, columns)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog)
    }

    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.inner.connect_again()
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}

/// The values of `updated_at`: its type, its value when the first load begins and those of
/// two later changes, each as SQL.
struct Marks {
    kind: &'static str,
    values: [&'static str; 3],
}

/// Dates near the clock of Mergus, dates of a source whose clock is years ahead, and numbers.
const MARKS: [Marks; 3] = [
    Marks {
        kind: "TIMESTAMP",
        values: [
            "'2026-01-01 10:00:00'",
            "'2026-01-03 10:00:00'",
            "'2026-01-05 10:00:00'",
        ],
    },
    Marks {
        kind: "TIMESTAMP",
        values: [
            "'2031-01-01 10:00:00'",
            "'2031-01-03 10:00:00'",
            "'2031-01-05 10:00:00'",
        ],
    },
    Marks {
        kind: "BIGINT",
        values: ["100", "200", "300"],
    },
];

impl Marks {
    /// The value `at` in the text DuckDB gives for it.
    fn text(&self, at: usize) -> Option<String> {
        Some(self.values[at].trim_matches('\'').to_owned())
    }
}

/// The source `erp` and the stores its table `sales` is loaded into.
struct Shop {
    world: World,
    attached: AttachedSource,
    meanwhile: Meanwhile,
    source: Source,
    table: DeclaredTable,
}

impl Shop {
    /// `sales` with rows 1 to 6, each of amount 0 and marked with the first of `marks`.
    fn new(marks: &Marks) -> Self {
        let database = RealDatabase::new(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")));
        let mut inner = database.connect(&DatabaseLocation::InMemory).unwrap();
        for statement in [
            sql!("CREATE SCHEMA erp"),
            sql!(
                "CREATE TABLE erp.sales (sale_id BIGINT, amount BIGINT, updated_at {kind})",
                kind = SqlText::external(marks.kind)
            ),
            sql!(
                "INSERT INTO erp.sales SELECT range, 0, {mark} FROM range(1, 7)",
                mark = SqlText::external(marks.values[0])
            ),
        ] {
            inner.execute(&statement, &[]).unwrap();
        }
        let meanwhile = Meanwhile::default();
        let connection = Changing {
            inner,
            meanwhile: Arc::clone(&meanwhile),
            chunks: 0,
        };
        let source = source(json!({ "deletes": "none" }));
        Self {
            world: World::new(),
            attached: AttachedSource {
                connection: Box::new(connection),
                alias: "erp".to_owned(),
                identity: EngineIdentity {
                    engine: DatabaseEngine::DuckDb,
                    version: "v1.4.2".to_owned(),
                },
            },
            meanwhile,
            table: declared(&source),
            source,
        }
    }

    /// The same, with a `compare` in every load.
    fn comparing(marks: &Marks) -> Self {
        let mut shop = Self::new(marks);
        shop.source = source(json!({ "deletes": "compare", "delete_check": "every_run" }));
        shop.table = declared(&shop.source);
        shop
    }

    fn execute(&mut self, statement: &str) {
        let statement = SqlText::external(statement);
        self.attached.connection.execute(&statement, &[]).unwrap();
    }

    /// Loads `sales` in a process that dies after `crash` commits.
    fn dies(&mut self, crash: usize) {
        let (source, table) = (&self.source, &self.table);
        let loaded = self
            .world
            .load(&mut self.attached, source, table, CHUNK, Some(crash));
        assert!(loaded.is_err(), "no crash after {crash} commits");
    }

    fn load(&mut self) -> LoadOutcome {
        let (source, table) = (&self.source, &self.table);
        self.world
            .load(&mut self.attached, source, table, CHUNK, None)
            .unwrap()
    }

    /// The amount of each current row, by key.
    fn amounts(&self) -> Vec<i64> {
        let rows = versions(&self.world.current());
        rows.iter().map(|(_, amount, _)| *amount).collect()
    }
}

/// Sets the amount of the rows `ids` of `sales` to `amount`, marked with `mark`.
fn change(ids: &str, amount: i64, mark: &str) -> String {
    sql!(
        "UPDATE erp.sales SET amount = {amount}, updated_at = {mark} WHERE sale_id IN ({ids})",
        amount = SqlText::external(amount.to_string()),
        mark = SqlText::external(mark),
        ids = SqlText::external(ids)
    )
    .into()
}

/// Changes the first row, then the last one: a load that ends with the mark of the last one
/// never reads the first again.
fn change_both(marks: &Marks) -> String {
    let [_, first, last] = marks.values;
    let mark = format!(
        "CAST(CASE sale_id WHEN 1 THEN {first} ELSE {last} END AS {})",
        marks.kind
    );
    change("1, 6", 7, &mark)
}

/// The first row, already read, and the last one change while the load is interrupted: the
/// load reads the last one, and the next load both.
#[test]
fn mg_req_0465_change_during_a_load_is_not_lost() {
    for marks in &MARKS {
        for crash in 1..=4 {
            let mut shop = Shop::new(marks);
            shop.dies(crash);
            shop.execute(&change_both(marks));
            let resumed = shop.load();
            assert!(resumed.resumed);
            assert_eq!(resumed.watermark, marks.text(0), "crash after {crash}");
            // Every row is current, also when the source had none left to read.
            let last = if crash < 3 { 7 } else { 0 };
            assert_eq!(shop.amounts(), [0, 0, 0, 0, 0, last], "crash after {crash}");
            let next = shop.load();
            assert_eq!(next.watermark, marks.text(2));
            assert_eq!(shop.amounts(), [7, 0, 0, 0, 0, 7], "crash after {crash}");
            // Each version once: the last row, read above the bound by a load interrupted
            // before its third chunk, is not another version when it is read again.
            let changes = shop.world.changes(&shop.table).num_rows();
            let expected = if crash < 3 { 7 } else { 8 };
            assert_eq!(changes, expected, "crash after {crash}");
        }
    }
}

/// A load that nobody interrupts, and that takes longer than `overlap`.
#[test]
fn mg_req_0465_change_during_a_long_load_is_not_lost() {
    for marks in &MARKS {
        let mut shop = Shop::new(marks);
        *shop.meanwhile.lock().unwrap() = Some((1, change_both(marks)));
        assert_eq!(shop.load().watermark, marks.text(0));
        assert_eq!(shop.amounts(), [0, 0, 0, 0, 0, 7]);
        assert_eq!(shop.load().watermark, marks.text(2));
        assert_eq!(shop.amounts(), [7, 0, 0, 0, 0, 7]);
    }
}

/// The second interruption keeps the bound of the beginning, also in a load that starts from
/// a watermark.
#[test]
fn mg_req_0465_change_between_two_interruptions_is_not_lost() {
    for marks in &MARKS {
        let mut shop = Shop::new(marks);
        shop.load();
        shop.execute(&change("1, 2, 3, 4, 5, 6", 1, marks.values[1]));
        shop.dies(1);
        shop.execute(&change("1", 7, marks.values[2]));
        shop.dies(1);
        shop.execute(&change("6", 7, marks.values[2]));
        assert_eq!(shop.load().watermark, marks.text(1));
        assert_eq!(shop.amounts(), [1, 1, 1, 1, 1, 7]);
        assert_eq!(shop.load().watermark, marks.text(2));
        assert_eq!(shop.amounts(), [7, 1, 1, 1, 1, 7]);
    }
}

/// Raw as 0.9.1 left it: the rows of an unfinished load, and no table of bounds
/// (MG-REQ-0465.3).
#[test]
fn mg_req_0465_3_a_load_left_by_an_earlier_version_keeps_the_watermark() {
    for marks in &MARKS {
        let mut shop = Shop::new(marks);
        shop.dies(1);
        let rows = shop.world.raw.latest("erp__sales__changes");
        shop.world.raw = Default::default();
        let schema = rows.schema();
        let rows = arrow::array::RecordBatchIterator::new([Ok(rows)], schema);
        let raw = &mut shop.world.raw;
        raw.write("erp__sales__changes", WriteMode::Append, Box::new(rows))
            .unwrap();
        raw.commit().unwrap();
        shop.execute(&change_both(marks));
        let resumed = shop.load();
        assert!(resumed.resumed);
        assert_eq!(resumed.watermark, None);
        assert_eq!(shop.load().watermark, marks.text(2));
        assert_eq!(shop.amounts(), [7, 0, 0, 0, 0, 7]);
    }
}

/// The row of `raw._load_bounds` comes with the first rows of its load, the next load that
/// writes rows replaces it, and a load that changes nothing commits nothing (MG-REQ-0465.1,
/// MG-REQ-0465.5).
#[test]
fn mg_req_0465_5_one_bound_for_each_table() {
    let marks = &MARKS[2];
    let mut shop = Shop::new(marks);
    shop.dies(1);
    let row = |shop: &Shop| {
        let bounds = shop.world.raw.latest("_load_bounds");
        let schema = bounds.schema();
        let names: Vec<&String> = schema.fields().iter().map(|field| field.name()).collect();
        assert_eq!(names, ["source", "table", "load_id", "column", "bound"]);
        let cells = names.iter().map(|name| texts(&bounds, name));
        cells
            .map(|cells| {
                let [cell] = cells.try_into().unwrap();
                cell.unwrap()
            })
            .collect::<Vec<String>>()
    };
    let first = shop.load().load_id;
    assert_eq!(row(&shop), ["erp", "sales", &first, "updated_at", "100"]);
    let commits = shop.world.raw.commits();
    assert_eq!(shop.load().watermark, marks.text(0));
    assert_eq!(shop.world.raw.commits(), commits);
    assert_eq!(row(&shop), ["erp", "sales", &first, "updated_at", "100"]);
    shop.execute(&change("2", 7, marks.values[1]));
    let third = shop.load().load_id;
    assert_eq!(row(&shop), ["erp", "sales", &third, "updated_at", "200"]);
}

/// A bound of a column that is no longer the incremental one does not count (MG-REQ-0465.6).
#[test]
fn mg_req_0465_6_a_bound_of_another_column_does_not_count() {
    let mut shop = Shop::new(&MARKS[2]);
    shop.dies(1);
    shop.source = source(json!({ "deletes": "none", "incremental": "amount" }));
    shop.table = declared(&shop.source);
    let resumed = shop.load();
    assert!(resumed.resumed);
    assert_eq!(resumed.watermark, None);
}

/// A source with no value in its incremental column keeps the previous watermark
/// (MG-REQ-0465.2).
#[test]
fn mg_req_0465_2_no_value_keeps_the_watermark() {
    let mut shop = Shop::new(&MARKS[2]);
    assert_eq!(shop.load().watermark, MARKS[2].text(0));
    shop.execute("UPDATE erp.sales SET updated_at = NULL");
    assert_eq!(shop.load().watermark, MARKS[2].text(0));
}

/// The first load of a source with no value in its incremental column writes that there is
/// none, and leaves no watermark (MG-REQ-0465.2).
#[test]
fn mg_req_0465_2_a_load_without_a_bound_says_so() {
    let mut shop = Shop::new(&MARKS[2]);
    shop.execute("UPDATE erp.sales SET updated_at = NULL");
    shop.dies(1);
    let bounds = shop.world.raw.latest("_load_bounds");
    assert_eq!(texts(&bounds, "bound"), [None]);
    let resumed = shop.load();
    assert!(resumed.resumed);
    assert_eq!(resumed.watermark, None);
    assert_eq!(shop.amounts(), [0; 6]);
}
