//! Helpers of the tests: a temporary project, a real `ops.duckdb` and readers of its rows.

#![allow(dead_code, reason = "each test file uses a part of the helpers")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow::array::{Array, StringArray};
use mergus_ops::{Journal, LineKind, OpsSettings, OpsStore, clean, prepare};
use mergus_ports::Timestamp;
use mergus_ports::real::{RealDatabase, RealFileSystem};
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
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "ops-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The default settings of the project at `root`.
pub fn settings(root: &Path) -> OpsSettings {
    OpsSettings::of_project(root, None)
}

/// A real database whose extension cache is under `root`.
pub fn database(root: &Path) -> RealDatabase {
    RealDatabase::new(&root.join("cache"))
}

/// The clock at `NOW`.
pub fn clock() -> SimClock {
    SimClock::new(1, Timestamp::from_unix_nanos(NOW), ClockFaults::default())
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

/// An `ops.steps` row of `run` for `model`.
pub fn step(run: &str, model: &str, rows: i64, timestamp: &str) -> Value {
    json!({
        "run_id": run, "step_id": format!("s_{model}"), "model": model, "engine": "duckdb",
        "status": "succeeded", "rows": rows, "bytes": 10, "duration_ms": 20,
        "peak_memory_bytes": null, "spill_bytes": null,
        "started_at": timestamp, "finished_at": timestamp,
    })
}

/// Every value of the first column of `sql` on `store`, as text, `NULL` for a null.
pub fn strings(store: &mut OpsStore, sql: &str) -> Vec<String> {
    let text = format!("SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({sql})");
    let batches = store.connection().query_arrow(&text, &[]).unwrap();
    let mut values = Vec::new();
    for batch in &batches {
        let column = batch
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        for row in 0..column.len() {
            values.push(if column.is_null(row) {
                "NULL".to_owned()
            } else {
                column.value(row).to_owned()
            });
        }
    }
    values
}

/// Opens the ops database of `root` again.
pub fn reopen(root: &Path) -> OpsStore {
    OpsStore::open(&database(root), &FILES, &settings(root)).unwrap()
}

/// Runs the finalizer of `journal` at `now`, `end` being its `run_finished` event, then
/// deletes the journal; returns the runs retention removed.
pub fn finalize(
    root: &Path,
    settings: &OpsSettings,
    mut journal: Journal<'_>,
    end: &Value,
    now: Timestamp,
) -> Vec<String> {
    let pending = [(LineKind::Event, end.clone())];
    let prepared = prepare(
        &database(root),
        &FILES,
        settings,
        journal.path(),
        &pending,
        now,
    )
    .unwrap();
    journal.append(LineKind::Event, end).unwrap();
    let expired = prepared.commit().unwrap();
    let path = journal.close();
    clean(&FILES, settings, &path, &expired);
    assert!(!path.exists());
    expired
}
