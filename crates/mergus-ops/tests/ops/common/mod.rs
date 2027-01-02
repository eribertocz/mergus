//! Helpers of the tests: a temporary project, a real `operations.sqlite` and readers of its rows.

#![allow(dead_code, reason = "each test file uses a part of the helpers")]

pub mod alerts;

use std::path::{Path, PathBuf};

use arrow::array::Array;
use arrow::util::display::array_value_to_string;
use mergus_ops::{
    Journal, JournalLines, LineKind, OpsPlace, OpsSettings, OpsStore, clean, prepare,
};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Environment as _, FileSystem, SqlText, SqlValue, Timestamp, quote_qualified, sql,
};
use mergus_sim::{ClockFaults, SimClock};
use serde_json::{Value, json};

/// 2026-11-22T23:15:14Z.
pub const NOW: i128 = 1_795_389_314_000_000_000;

/// Nanoseconds in a day.
pub const DAY: i128 = 86_400_000_000_000;

/// A run id.
pub const RUN: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

/// A new empty directory for one test.
pub fn temp_root(name: &str) -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("ops-{name}"))
}

/// The default settings of the project at `root`.
pub fn settings(root: &Path) -> OpsSettings {
    settings_with(root, None)
}

/// The settings of the project at `root` whose `code/project.toml` is `project`: its operations in its
/// folder and its work beside it.
pub fn settings_with(root: &Path, project: Option<&Value>) -> OpsSettings {
    OpsSettings::new(OpsPlace::in_project(root), root.join("work"), project)
}

/// The file of the operations of `settings`.
pub fn file(settings: &OpsSettings) -> &Path {
    settings.place.file().unwrap()
}

/// The name that a statement writes the table `name` by: a query reads the view of its name.
pub fn table(name: &str) -> SqlText {
    quote_qualified(&["operations", "main", name])
}

/// A real database, with the extensions of the cache of the user: Windows cannot delete one that
/// is loaded, so none is in the folder of a test.
pub fn database() -> RealDatabase {
    RealDatabase::new(&RealEnvironment.cache_dir().unwrap())
}

/// The clock at `NOW`.
pub fn clock() -> SimClock {
    SimClock::new(1, Timestamp::from_unix_nanos(NOW), ClockFaults::default())
}

/// The clock at `now`.
pub fn clock_at(now: Timestamp) -> SimClock {
    SimClock::new(1, now, ClockFaults::default())
}

/// The real file system.
pub const FILES: RealFileSystem = RealFileSystem;

/// The `mergus_events` document of type `kind` of run `run`, at `timestamp`, with `extra`.
pub fn event(run: &str, kind: &str, sequence: i64, timestamp: &str, extra: Value) -> Value {
    let mut event = json!({
        "contract": "mergus_events",
        "contract_version": 1,
        "type": kind,
        "run_id": run,
        "sequence": sequence,
        "timestamp": timestamp,
    });
    if let (Some(event), Value::Object(extra)) = (event.as_object_mut(), extra) {
        event.extend(extra);
    }
    event
}

/// The `run_started` event of `run` at `timestamp`.
pub fn started(run: &str, timestamp: &str) -> Value {
    event(
        run,
        "run_started",
        1,
        timestamp,
        json!({"command": "run", "arguments": ["run"], "environment": "prod"}),
    )
}

/// The `run_finished` event of `run` at `timestamp`, with `exit_code`.
pub fn finished(run: &str, timestamp: &str, exit_code: i64) -> Value {
    let status = if exit_code == 0 {
        "succeeded"
    } else {
        "failed"
    };
    event(
        run,
        "run_finished",
        9,
        timestamp,
        json!({"status": status, "exit_code": exit_code, "retryable": false, "duration_ms": 1500}),
    )
}

/// A `steps` row of `run` for `model`.
pub fn step(run: &str, model: &str, rows: i64, timestamp: &str) -> Value {
    json!({
        "run_id": run, "step_id": format!("s_{model}"), "model": model, "engine": "duckdb",
        "status": "succeeded", "rows": rows, "bytes": 10, "duration_ms": 20,
        "peak_memory_bytes": null, "spill_bytes": null,
        "started_at": timestamp, "finished_at": timestamp,
    })
}

/// Every value of the first column of `sql` on `store`, as text, `NULL` for a null.
pub fn strings(store: &mut OpsStore, sql: &SqlText) -> Vec<String> {
    query(store, sql, &[])
}

/// Every value of the first column of `sql` with `params` on `store`, as text.
pub fn query(store: &mut OpsStore, sql: &SqlText, params: &[SqlValue]) -> Vec<String> {
    let batches = store.query(sql, params).unwrap();
    let mut values = Vec::new();
    for batch in &batches {
        let column = batch.column(0);
        for row in 0..column.len() {
            values.push(if column.is_null(row) {
                "NULL".to_owned()
            } else {
                array_value_to_string(column, row).unwrap()
            });
        }
    }
    values
}

/// Opens the operations of `root` again.
pub fn reopen(root: &Path) -> OpsStore {
    OpsStore::open(&database(), &FILES, &settings(root), &clock()).unwrap()
}

/// Runs the finalizer of `journal` at `now`, `end` being its `run_finished` event, then
/// deletes the journal; returns the runs retention removed.
pub fn finalize(
    settings: &OpsSettings,
    mut journal: Journal<'_>,
    end: &Value,
    now: Timestamp,
) -> Vec<String> {
    let pending = [(LineKind::Event, end.clone())];
    let prepared = prepare(
        &database(),
        &FILES,
        settings,
        journal.path(),
        &pending,
        &clock_at(now),
    )
    .unwrap();
    journal.append(LineKind::Event, end).unwrap();
    let expired = prepared.commit(&FILES, settings).unwrap();
    let path = journal.close();
    clean(&FILES, settings, &path, &expired);
    assert!(!FILES.exists(&path).unwrap());
    expired
}

/// Keeps `report` as the report of `run`, whatever it holds.
pub fn keep_report(root: &Path, run: &str, report: &Value) {
    let insert = sql!(
        "INSERT INTO {into} VALUES (?, 'prod', ?)",
        into = table("reports")
    );
    let row = [
        SqlValue::Text(run.to_owned()),
        SqlValue::Text(report.to_string()),
    ];
    reopen(root).execute(&insert, &row).unwrap();
}

/// The journal of the run `run` with `lines`, as it is read from its file.
pub fn journal_of(run: &str, lines: &[(LineKind, Value)]) -> JournalLines {
    let text: String = lines
        .iter()
        .map(|(kind, data)| format!("{}\n", json!({"kind": kind.name(), "data": data})))
        .collect();
    let read = JournalLines::parse("journal", &text).unwrap();
    assert_eq!(read.run_id, run);
    read
}
