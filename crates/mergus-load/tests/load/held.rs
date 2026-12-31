//! MG-REQ-0406 and MG-REQ-1031.2: a column raw does not have yet, with no `[pii]` decision,
//! that the PII detector flags is held: it never reaches raw, the other columns load, and the
//! load reports an `MG-1008` warning naming it. The source is a real DuckDB in memory, and
//! the store is a storage adapter in memory.

use crate::raw::memory;

use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};

use arrow::array::RecordBatch;
use mergus_adapter::VersionRef;
use mergus_load::{LoadError, LoadOutcome, Stores, TableLoad, load_table};
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, LoadedExtension,
    PortError, SqlText, SqlValue, Timestamp, sql,
};
use mergus_project::{ConfigFile, Source};
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, declared_tables};
use serde_json::{Value, json};

use memory::Memory;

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
fn source(pii: Value) -> Source {
    declaring(json!({ "key": "id" }), pii)
}

#[cfg(test)]
/// The source `erp` declaring `customers` as `table`, with the decisions `pii`.
fn declaring(table: Value, pii: Value) -> Source {
    let value = json!({
        "kind": "database",
        "engine": "duckdb",
        "tables": { "customers": table },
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
/// A DuckDB in memory, attached as `erp` after `setup` ran on it, with the statements sent to
/// it.
fn attached(setup: &[&str]) -> (AttachedSource, Arc<Mutex<Vec<String>>>) {
    let cache = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mergus-held");
    let database = RealDatabase::new(&cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection
        .execute(&sql!("ATTACH ':memory:' AS erp"), &[])
        .unwrap();
    for sql in setup {
        connection.execute(&SqlText::external(*sql), &[]).unwrap();
    }
    let sent = Arc::new(Mutex::new(Vec::new()));
    let attached = AttachedSource {
        connection: Box::new(Recording {
            inner: connection,
            sent: Arc::clone(&sent),
        }),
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
struct World {
    store: Memory,
    work: crate::work::Work,
}

#[cfg(test)]
impl World {
    /// Loads `customers` of `source` from a DuckDB in memory after `setup` ran on it, by
    /// chunks of `chunk` rows when given, with the statements sent to it.
    fn load(
        &mut self,
        source: &Source,
        setup: &[&str],
        chunk: Option<u32>,
    ) -> (LoadOutcome, Vec<String>) {
        let (outcome, sent) = self.try_load(source, setup, chunk);
        (outcome.unwrap(), sent)
    }

    /// [`World::load`], which may fail.
    fn try_load(
        &mut self,
        source: &Source,
        setup: &[&str],
        chunk: Option<u32>,
    ) -> (Result<LoadOutcome, LoadError>, Vec<String>) {
        let (mut attached, sent) = attached(setup);
        let table = declared_tables(source).remove(0);
        let hours = i128::try_from(self.store.commits()).unwrap();
        let clock = SimClock::new(
            7,
            Timestamp::from_unix_nanos(hours * 3_600_000_000_000),
            ClockFaults::default(),
        );
        let random = SimRandom::new(7);
        let version = |commits: usize| (commits > 0).then(|| VersionRef::new(commits.to_string()));
        let load = TableLoad {
            source,
            table: &table,
            chunk_rows: chunk.and_then(NonZeroU32::new),
            version: version(self.store.commits()),
            pii_key: None,
        };
        let mut stores = Stores {
            store: &mut self.store,
            clock: &clock,
            random: &random,
            cancel: None,
            witness: None,
            parts: self.work.parts(),
        };
        let outcome = load_table(&mut stores, &mut attached, &load);
        let sent = sent.lock().unwrap().clone();
        (outcome, sent)
    }

    /// The names of the columns of `table` in raw.
    fn columns(&self, table: &str) -> Vec<String> {
        self.store
            .latest(table)
            .schema()
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .filter(|name| !name.starts_with('_'))
            .collect()
    }
}

#[cfg(test)]
/// The incident MG-REQ-0406.2 gives column `column`, of `kind`, of `erp.customers`.
fn incident(column: &str, kind: &str) -> String {
    format!(
        "table erp.customers: column {column} looks personal ({kind}) and was not loaded; add \
         one of these lines under [pii] in code/sources/erp.toml:\n\
         \"customers.{column}\" = \"block\"\n\
         \"customers.{column}\" = \"pseudonymize\"\n\
         \"customers.{column}\" = {{ allow = true, reason = \"<why>\" }}\n\
         \"customers.{column}\" = {{ none = true, reason = \"<why>\" }}"
    )
}

#[cfg(test)]
/// The incidents of `outcome`, each checked to carry `MG-1008`.
fn incidents(outcome: &LoadOutcome) -> Vec<String> {
    outcome
        .held
        .iter()
        .map(|held| {
            assert_eq!(held.code(), "MG-1008");
            held.to_string()
        })
        .collect()
}

#[test]
fn mg_req_1031_2_flagged_column_held_from_first_load() {
    // `email` is flagged by its name, `contact` by its values, whose first non-null one is in
    // the second chunk: the sample is taken before anything is written.
    let setup = [
        "CREATE TABLE erp.customers (id BIGINT, email VARCHAR, contact VARCHAR, city VARCHAR)",
        "INSERT INTO erp.customers VALUES (1, 'ana@example.com', NULL, 'Lima'), \
         (2, 'bob@example.com', 'bob@example.com', 'Cusco'), \
         (3, NULL, 'eva@example.org', 'Quito')",
    ];
    let mut world = World::default();
    let (outcome, sent) = world.load(&source(json!({})), &setup, Some(1));
    // MG-REQ-0406.1: a column its name flags is never read.
    assert!(sent.iter().all(|sql| !sql.contains("email")), "{sent:?}");
    for table in ["raw.customers", "raw.customers__changes"] {
        assert_eq!(world.columns(table), ["id", "city"], "{table}");
    }
    assert_eq!(world.store.latest("raw.customers").num_rows(), 3);
    assert_eq!(
        incidents(&outcome),
        [incident("email", "email"), incident("contact", "email")]
    );
    // MG-REQ-0406.3: no notice at a table's first load.
    assert!(outcome.passed.is_empty(), "{:?}", outcome.passed);
}

/// A load that goes on keeps what its beginning decided: the rows it has not read yet look like
/// nothing personal, and the column stays out of raw all the same.
#[test]
fn mg_req_0406_1_a_load_that_goes_on_holds_what_it_held() {
    let setup = [
        "CREATE TABLE erp.customers (id BIGINT, contact VARCHAR, city VARCHAR)",
        "INSERT INTO erp.customers VALUES (1, 'by post', 'Lima'), (2, 'by post', 'Cusco'), \
         (3, 'by post', 'Quito')",
    ];
    let mut world = World::default();
    world.work.start(Some(crate::work::Dies::AfterParts(1)));
    let personal = ["UPDATE erp.customers SET contact = '+51 999 888 777'"];
    let first = [&setup[..], &personal[..]].concat();
    let died = world.try_load(&source(json!({})), &first, Some(1)).0;
    assert!(died.is_err());
    world.work.start(None);
    let (outcome, _) = world.load(&source(json!({})), &setup, Some(1));
    assert!(outcome.resumed);
    assert_eq!(incidents(&outcome), [incident("contact", "phone")]);
    assert_eq!(world.columns("raw.customers"), ["id", "city"]);
}

#[test]
fn mg_req_0406_suspected_pii_column_held() {
    let create = "CREATE TABLE erp.customers (id BIGINT, city VARCHAR)";
    let first = "INSERT INTO erp.customers VALUES (1, 'Lima'), (2, 'Cusco')";
    let mut world = World::default();
    let (outcome, _) = world.load(&source(json!({})), &[create, first], None);
    assert!(outcome.held.is_empty() && outcome.passed.is_empty());
    // Two columns appear: one flagged by its name, one by its values. (A load that adds a
    // column to raw is the notice's case, tested on files: a table of a database source
    // whose columns grow is not loaded by chunks yet.)
    let added = [
        create,
        "ALTER TABLE erp.customers ADD COLUMN mobile VARCHAR",
        "ALTER TABLE erp.customers ADD COLUMN memo VARCHAR",
        "INSERT INTO erp.customers VALUES (1, 'Lima', '+51 999 888 777', 'ana@example.com'), \
         (2, 'Cusco', NULL, 'bob@example.com'), (3, 'Quito', NULL, NULL)",
    ];
    let (outcome, sent) = world.load(&source(json!({})), &added, None);
    assert!(sent.iter().all(|sql| !sql.contains("mobile")), "{sent:?}");
    assert_eq!(world.columns("raw.customers"), ["id", "city"]);
    assert_eq!(world.store.latest("raw.customers").num_rows(), 3);
    assert_eq!(
        incidents(&outcome),
        [incident("mobile", "phone"), incident("memo", "email")]
    );
    // MG-REQ-0406.4: nothing is stored; the columns are checked again until decided.
    let (outcome, _) = world.load(&source(json!({})), &added, None);
    assert_eq!(
        incidents(&outcome),
        [incident("mobile", "phone"), incident("memo", "email")]
    );
    assert!(outcome.passed.is_empty(), "{:?}", outcome.passed);
    let decided = source(json!({
        "customers.memo": "block",
        "customers.mobile": "block",
    }));
    let (outcome, _) = world.load(&decided, &added, None);
    assert!(outcome.held.is_empty(), "{:?}", outcome.held);
    assert_eq!(world.columns("raw.customers"), ["id", "city"]);
}

#[cfg(test)]
/// MG-REQ-0406.6: loading `customers` as `table` from the source after `setup` stops the table
/// with `MG-1009` before anything is written, naming `column` and the two decisions it takes.
fn required_column_stops_the_table(table: Value, setup: &[&str], column: &str, kind: &str) {
    let mut world = World::default();
    let (outcome, _) = world.try_load(&declaring(table, json!({})), setup, Some(1));
    let error = outcome.unwrap_err();
    assert_eq!(error.code(), Some("MG-1009"), "{error}");
    let message = error.to_string();
    let lines = [
        format!("table erp.customers: column {column} looks personal ({kind})"),
        format!("\"customers.{column}\" = {{ allow = true, reason = \"<why>\" }}"),
        format!("\"customers.{column}\" = {{ none = true, reason = \"<why>\" }}"),
    ];
    for line in lines {
        assert!(message.contains(&line), "{message}");
    }
    assert!(!message.contains("\"block\""), "{message}");
    assert_eq!(world.store.failed_loads(), ["MG-1009"]);
}

#[test]
fn mg_req_0406_6_flagged_key_stops_the_table() {
    // The key `contact` is flagged by its values.
    let setup = [
        "CREATE TABLE erp.customers (contact VARCHAR, city VARCHAR)",
        "INSERT INTO erp.customers VALUES ('ana@example.com', 'Lima'), \
         ('bob@example.com', 'Cusco')",
    ];
    let table = json!({ "key": "contact" });
    required_column_stops_the_table(table, &setup, "contact", "email");
}

#[test]
fn mg_req_0406_6_flagged_incremental_column_stops_the_table() {
    let setup = [
        "CREATE TABLE erp.customers (id BIGINT, email_sent_at TIMESTAMP)",
        "INSERT INTO erp.customers VALUES (1, TIMESTAMP '2026-01-01 10:00:00')",
    ];
    let table = json!({ "key": "id", "incremental": "email_sent_at" });
    required_column_stops_the_table(table, &setup, "email_sent_at", "email");
}

#[test]
fn mg_req_0406_6_flagged_deletes_column_stops_the_table() {
    let setup = [
        "CREATE TABLE erp.customers (id BIGINT, phone_removed BOOLEAN)",
        "INSERT INTO erp.customers VALUES (1, false)",
    ];
    let table = json!({ "key": "id", "deletes": { "column": "phone_removed" } });
    required_column_stops_the_table(table, &setup, "phone_removed", "phone");
}

/// MG-REQ-0460.1: a sample that takes more than four chunks, the last one empty here, holds
/// none of them: they are read
/// again, and every row loads once.
#[test]
fn mg_req_0460_1_a_long_sample_is_read_again() {
    let create = "CREATE TABLE erp.customers (id BIGINT, city VARCHAR)";
    let three = "INSERT INTO erp.customers SELECT i, 'Lima' FROM range(3) t(i)";
    let four = "INSERT INTO erp.customers SELECT i, 'Lima' FROM range(4) t(i)";
    for (insert, rows, reads) in [(three, 3, 1), (four, 4, 2)] {
        let mut world = World::default();
        let (_, sent) = world.load(&source(json!({})), &[create, insert], Some(1));
        let first = sent.iter().find(|sql| sql.contains("LIMIT")).unwrap();
        let found = sent.iter().filter(|sql| *sql == first).count();
        assert_eq!(found, reads, "{rows} rows: {sent:#?}");
        assert_eq!(world.store.latest("raw.customers").num_rows(), rows);
    }
}
