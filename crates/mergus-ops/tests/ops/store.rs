//! Operations: where it lies and its tables (MG-REQ-0275, MG-REQ-0278).

#[cfg(test)]
use crate::common;

use common::{
    FILES, RUN, clock, database, file, finalize, finished, reopen, settings, settings_with,
    started, step, strings, temp_root,
};
use mergus_ops::{Journal, LineKind, OpsPlace, OpsSettings, OpsStore, tables::TABLES};
use mergus_ports::{Clock as _, FileSystem, sql};
use serde_json::json;

/// The columns of section 2 of the contract `mergus_operations` 1.0.0, as DuckDB describes them:
/// table, column, type and nullability, in order.
const CONTRACT: &[(&str, &str)] = &[
    (
        "runs",
        "run_id VARCHAR NO, command VARCHAR NO, environment VARCHAR NO, actor_id VARCHAR YES, actor_kind VARCHAR YES, started_at TIMESTAMP NO, finished_at TIMESTAMP YES, duration_ms BIGINT YES, status VARCHAR NO, exit_code INTEGER YES, manifest_id VARCHAR YES",
    ),
    (
        "steps",
        "run_id VARCHAR NO, step_id VARCHAR NO, model VARCHAR NO, engine VARCHAR NO, status VARCHAR NO, rows BIGINT YES, bytes BIGINT YES, duration_ms BIGINT YES, peak_memory_bytes BIGINT YES, spill_bytes BIGINT YES, started_at TIMESTAMP NO, finished_at TIMESTAMP YES",
    ),
    (
        "quality",
        "run_id VARCHAR NO, model VARCHAR NO, test VARCHAR NO, kind VARCHAR NO, status VARCHAR NO, failing_rows BIGINT YES, measured BIGINT YES, recorded_at TIMESTAMP NO",
    ),
    (
        "profiles",
        "run_id VARCHAR NO, model VARCHAR NO, column_name VARCHAR NO, scope VARCHAR NO, row_count BIGINT NO, null_count BIGINT NO, null_ratio DOUBLE NO, distinct_count BIGINT NO, min_value VARCHAR YES, max_value VARCHAR YES, recorded_at TIMESTAMP NO",
    ),
    (
        "lineage",
        "run_id VARCHAR NO, model VARCHAR NO, column_name VARCHAR YES, input_table VARCHAR NO, input_column VARCHAR YES, recorded_at TIMESTAMP NO",
    ),
    (
        "alerts",
        "alert_id VARCHAR NO, run_id VARCHAR NO, kind VARCHAR NO, model VARCHAR YES, message VARCHAR NO, recipients VARCHAR NO, opened_at TIMESTAMP NO, resolved_at TIMESTAMP YES, environment VARCHAR YES",
    ),
    (
        "incidents",
        "incident_id VARCHAR NO, run_id VARCHAR NO, code VARCHAR NO, cause VARCHAR NO, affected_tables VARCHAR NO, owner VARCHAR YES, state VARCHAR NO, opened_at TIMESTAMP NO, resolved_at TIMESTAMP YES, environment VARCHAR YES",
    ),
    (
        "loads",
        "run_id VARCHAR NO, source VARCHAR NO, table_name VARCHAR NO, mode VARCHAR NO, rows BIGINT YES, watermark VARCHAR YES, status VARCHAR NO, started_at TIMESTAMP NO, finished_at TIMESTAMP YES",
    ),
    (
        "daily_summary",
        "day DATE NO, model VARCHAR NO, runs BIGINT NO, succeeded BIGINT NO, duration_ms BIGINT NO, rows BIGINT NO, tests_passed BIGINT NO, tests_warned BIGINT NO, tests_failed BIGINT NO",
    ),
    (
        "journal",
        "run_id VARCHAR NO, line_number BIGINT NO, line VARCHAR NO",
    ),
    (
        "reports",
        "run_id VARCHAR NO, environment VARCHAR NO, report VARCHAR NO",
    ),
    ("schedule", "environment VARCHAR NO, state VARCHAR NO"),
    ("audit_log", "line_number BIGINT NO, line VARCHAR NO"),
    ("contract", "contract VARCHAR NO, version VARCHAR NO"),
];

/// MG-REQ-0275: the views that every query reads have the columns and the types of the contract.
#[test]
fn mg_req_0275_operations_tables_match_the_contract() {
    let root = temp_root("schema");
    let mut store = reopen(&root);
    let columns = sql!(
        "SELECT column_name || ' ' || data_type FROM duckdb_columns() \
         WHERE database_name = 'operations' AND schema_name = 'main' AND NOT internal \
         AND table_name = 'runs' ORDER BY column_index"
    );
    let read = strings(&mut store, &columns);
    // SQLite keeps a time as text: the view gives it its type back.
    assert_eq!(read.len(), 11, "{read:?}");
    let typed = strings(
        &mut store,
        &sql!("SELECT column_type FROM (DESCRIBE runs) WHERE column_name = 'started_at'"),
    );
    assert_eq!(typed, ["TIMESTAMP"]);
    assert_eq!(TABLES.len(), CONTRACT.len());
    for (table, columns) in CONTRACT {
        let declared = mergus_ops::tables::table(table).unwrap();
        let listed = declared
            .columns
            .iter()
            .map(|column| {
                let null = if column.nullable { "YES" } else { "NO" };
                format!("{} {} {null}", column.name, column.kind.sql_type())
            })
            .collect::<Vec<_>>()
            .join(", ");
        assert_eq!(listed, *columns, "{table}");
    }
}

/// MG-REQ-0278 and MG-REQ-0536.1: operations is one file of the project, made with every table and
/// its contract when it is missing, and nothing makes it to read it.
#[test]
fn mg_req_0278_operations_is_made_when_it_is_missing() {
    let root = temp_root("location");
    let settings = settings(&root);
    let expected = root.join("mergus/operations/operations.sqlite");
    assert_eq!(file(&settings), expected);
    let read = OpsStore::read(&database(), &FILES, &settings).unwrap();
    assert!(read.is_none() && !FILES.exists(&expected).unwrap());

    for _ in 0..2 {
        let mut store = reopen(&root);
        let contract = sql!("SELECT contract || ' ' || version FROM contract ORDER BY contract");
        assert_eq!(
            strings(&mut store, &contract),
            ["mergus_operations 1.0.0", "state_version 2"]
        );
    }
}

/// MG-REQ-0278: a PostgreSQL connection that is not known stops each use with the reference of its
/// secret, and nothing is written elsewhere.
#[test]
fn mg_req_0278_operations_without_its_connection() {
    let root = temp_root("unknown");
    let place = OpsPlace::Unknown {
        name: "{ secret = \"pg\" }".to_owned(),
        reason: mergus_contracts::Text::verbatim("it has no value"),
    };
    let settings = OpsSettings::new(place, root.join("work"), Some(&json!({})));
    let opened = OpsStore::open(&database(), &FILES, &settings, &clock());
    let error = opened.err().unwrap().to_string();
    assert!(
        error.contains("{ secret = \"pg\" }") && error.contains("it has no value"),
        "{error}"
    );
    assert!(!FILES.exists(&root.join("mergus")).unwrap());
}

/// MG-REQ-0536.2 and .3: the journal of a run that ended is in operations line by line, without the
/// rows of a failed test, which are in the work folder until that test passes.
#[test]
fn mg_req_0536_no_row_of_the_company_is_in_operations() {
    let root = temp_root("no-row");
    let settings = settings_with(&root, None);
    let at = "2026-11-22T23:15:14.000Z";
    let quality = |status: &str| {
        json!({"run_id": RUN, "model": "orders", "test": "unique(id)", "kind": "test",
            "status": status, "failing_rows": null, "measured": null, "recorded_at": at})
    };
    let run = |rows: &[(LineKind, serde_json::Value)]| {
        let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
        journal.append(LineKind::Event, &started(RUN, at)).unwrap();
        journal
            .append(LineKind::Step, &step(RUN, "orders", 2, at))
            .unwrap();
        for (kind, row) in rows {
            journal.append(*kind, row).unwrap();
        }
        let end = finished(RUN, at, 0);
        finalize(&settings, journal, &end, clock().now());
    };
    let row = json!({"run_id": RUN, "model": "orders", "test": "unique(id)", "row_number": 1,
        "row": {"customer": "of the company"}, "recorded_at": at});
    let failed = [
        (LineKind::Quality, quality("failed")),
        (LineKind::FailingRow, row),
    ];
    run(&failed);
    let kept = || FILES.list_dir(&settings.failing_rows()).unwrap();
    assert_eq!(kept().len(), 1);
    let sample = String::from_utf8(FILES.read(&kept()[0]).unwrap()).unwrap();
    assert!(sample.contains("of the company"));
    let held = FILES.read(file(&settings)).unwrap();
    let text = String::from_utf8_lossy(&held);
    assert!(text.contains("unique(id)") && !text.contains("of the company"));
    let mut store = reopen(&root);
    let lines = strings(
        &mut store,
        &sql!("SELECT line FROM journal ORDER BY line_number"),
    );
    assert_eq!(lines.len(), 4, "{lines:?}");
    drop(store);

    run(&[(LineKind::Quality, quality("passed"))]);
    assert!(kept().is_empty());
}

/// A file that is no database is told as DuckDB says it.
#[test]
fn mg_req_0536_a_file_that_is_no_database_is_told() {
    let root = temp_root("no-database");
    let settings = settings(&root);
    let file = file(&settings);
    FILES.create_dir_all(file.parent().unwrap()).unwrap();
    FILES.write(file, &[b'x'; 4096]).unwrap();
    let read = OpsStore::read(&database(), &FILES, &settings).err();
    let written = OpsStore::open(&database(), &FILES, &settings, &clock()).err();
    for error in [read.unwrap(), written.unwrap()] {
        let told = error.to_string();
        assert!(told.contains("not a database"), "{told}");
    }
}
