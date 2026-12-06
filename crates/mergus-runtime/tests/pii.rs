//! MG-REQ-1031: PII decisions are applied during extraction, from the first load, so that
//! blocked and pseudonymized values never reach raw. The source is a real DuckDB in memory,
//! and raw and ops are storage adapters in memory.

#[allow(dead_code, reason = "shared with the raw tests, which use all of it")]
#[path = "raw/memory.rs"]
mod memory;

use std::sync::{Arc, Mutex};

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, LoadedExtension,
    PortError, SqlValue, Timestamp,
};
use mergus_project::{ConfigFile, Source};
use mergus_runtime::{LoadError, LoadOutcome, Stores, TableLoad, load_table};
use mergus_security::{NormalForm, PiiKey, SecretString};
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, declared_tables};
use serde_json::{Value, json};

use memory::Memory;

/// A key of 32 bytes.
const KEY: &str = "0123456789abcdef0123456789abcdef";

/// A connection that records every statement sent to the source.
struct Recording {
    inner: Box<dyn DatabaseConnection>,
    sent: Arc<Mutex<Vec<String>>>,
}

#[cfg(test)]
impl DatabaseConnection for Recording {
    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<usize, PortError> {
        self.sent.lock().unwrap().push(sql.to_owned());
        self.inner.execute(sql, params)
    }
    fn query_arrow(
        &mut self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.sent.lock().unwrap().push(sql.to_owned());
        self.inner.query_arrow(sql, params)
    }
    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }
    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog)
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

#[cfg(test)]
/// The table `customers`, two rows, attached as `erp` to a real DuckDB in memory, with the
/// statements sent to it.
fn attached(cache: &std::path::Path) -> (AttachedSource, Arc<Mutex<Vec<String>>>) {
    let database = RealDatabase::new(cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    for sql in [
        "ATTACH ':memory:' AS erp",
        "CREATE TABLE erp.customers (id BIGINT, email VARCHAR, phone VARCHAR, notes VARCHAR, \
         tax_id VARCHAR, joined DATE, city VARCHAR)",
        "INSERT INTO erp.customers VALUES \
         (1, ' Ana@Example.COM ', '+34 612 345 678', 'vip', '12.345.678-Z', DATE '2026-01-31', \
          'Lima'), \
         (2, NULL, '555-123-4567', NULL, NULL, NULL, 'Cusco')",
    ] {
        connection.execute(sql, &[]).unwrap();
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
/// Loads `customers` of `source` with `key` into `raw` and `ops`.
fn load(
    source: &Source,
    key: Option<&PiiKey>,
    (raw, ops): (&mut Memory, &mut Memory),
) -> (Result<LoadOutcome, LoadError>, Vec<String>) {
    let cache = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mergus-pii-cache");
    let (mut attached, sent) = attached(&cache);
    let table = declared_tables(source).remove(0);
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let random = SimRandom::new(7);
    let mut stores = Stores {
        raw,
        ops,
        clock: &clock,
        random: &random,
        cancel: None,
    };
    let load = TableLoad {
        source,
        table: &table,
        chunk_rows: None,
        raw_version: None,
        ops_version: None,
        pii_key: key,
    };
    let outcome = load_table(&mut stores, &mut attached, &load);
    let sent = sent.lock().unwrap().clone();
    (outcome, sent)
}

#[cfg(test)]
/// The values of column `name` of `batch` as text, NULL as `None`, by `id`.
fn column(batch: &RecordBatch, name: &str) -> Vec<Option<String>> {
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

#[test]
fn mg_req_1031_pii_applied_before_raw() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    let decided = source(json!({
        "customers.email": "pseudonymize",
        "customers.phone": "block",
        "customers.notes": { "allow": true, "reason": "support notes" },
        "customers.tax_id": { "pseudonymize": "digits" },
        "customers.joined": { "pseudonymize": "text" },
        "customers.city": { "none": true, "reason": "a city is not a person" },
    }));
    let (mut raw, mut ops) = (Memory::default(), Memory::default());
    let (outcome, sent) = load(&decided, Some(&key), (&mut raw, &mut ops));
    outcome.unwrap();
    decisions_reach_raw(&key, &raw, &sent);
    missing_column_stops_the_table(&key);
    no_key_reads_nothing(&decided);
}

#[cfg(test)]
/// MG-REQ-1031.3 and MG-REQ-1033: what raw holds after the load of `decided`, and what the
/// source was sent.
fn decisions_reach_raw(key: &PiiKey, raw: &Memory, sent: &[String]) {
    // MG-REQ-1031.3: a blocked column never leaves the source and is absent from raw.
    assert!(sent.iter().all(|sql| !sql.contains("phone")), "{sent:?}");
    for table in ["erp__customers", "erp__customers__changes"] {
        let rows = raw.latest(table);
        assert!(rows.column_by_name("phone").is_none(), "{table}");
        // MG-REQ-1033.2: the short form is `email` for a column the detector names an
        // email; `digits` and `text` are given; DuckDB writes the `DATE` as text.
        let pseudonym = |form, value| key.pseudonym(form, Some(value));
        assert_eq!(
            column(&rows, "email"),
            [pseudonym(NormalForm::Email, "ana@example.com"), None],
            "{table}"
        );
        assert_eq!(
            column(&rows, "tax_id"),
            [pseudonym(NormalForm::Digits, "12345678"), None]
        );
        assert_eq!(
            column(&rows, "joined"),
            [pseudonym(NormalForm::Text, "2026-01-31"), None]
        );
        assert_eq!(
            rows.schema().field_with_name("joined").unwrap().data_type(),
            &DataType::Utf8
        );
        // `allow` and `none` pass unchanged.
        assert_eq!(column(&rows, "notes"), [Some("vip".to_owned()), None]);
        assert_eq!(
            column(&rows, "city"),
            [Some("Lima".to_owned()), Some("Cusco".to_owned())]
        );
    }
}

#[cfg(test)]
/// MG-REQ-1031.1.
fn missing_column_stops_the_table(key: &PiiKey) {
    // MG-REQ-1031.1: a key naming a column the table does not have stops that table with
    // `MG-1005`, naming the table and the column; nothing reaches raw.
    let missing = source(json!({ "customers.mobile": "block" }));
    let (mut raw, mut ops) = (Memory::default(), Memory::default());
    let (outcome, _) = load(&missing, Some(key), (&mut raw, &mut ops));
    let error = outcome.unwrap_err();
    assert_eq!(error.code(), Some("MG-1005"));
    let message = error.to_string();
    assert!(
        message.contains("customers") && message.contains("mobile"),
        "{message}"
    );
    assert_eq!(raw.commits(), 0);
}

#[cfg(test)]
/// MG-REQ-1033.1: a pseudonymize decision without the key reads nothing.
fn no_key_reads_nothing(decided: &Source) {
    let (mut raw, mut ops) = (Memory::default(), Memory::default());
    let (outcome, sent) = load(decided, None, (&mut raw, &mut ops));
    assert_eq!(outcome.unwrap_err().code(), Some("MG-1003"));
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(raw.commits(), 0);
}
