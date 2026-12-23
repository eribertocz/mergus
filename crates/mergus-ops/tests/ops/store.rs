//! The ops database: where it lies and its tables (MG-REQ-0275, MG-REQ-0278).

#[cfg(test)]
use crate::common;

use std::path::Path;

use common::{FILES, database, query, settings, strings, temp_root};
use mergus_ops::{OpsSettings, OpsStore};
use mergus_ports::SqlValue;
use mergus_ports::{FileSystem, sql};
use serde_json::json;

/// The columns of section 2 of the contract `mergus_ops` 1.1.0, as DuckDB describes them:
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
        "failing_rows",
        "run_id VARCHAR NO, model VARCHAR NO, test VARCHAR NO, row_number INTEGER NO, row VARCHAR NO, recorded_at TIMESTAMP NO",
    ),
    (
        "daily_summary",
        "day DATE NO, model VARCHAR NO, runs BIGINT NO, succeeded BIGINT NO, duration_ms BIGINT NO, rows BIGINT NO, tests_passed BIGINT NO, tests_warned BIGINT NO, tests_failed BIGINT NO",
    ),
    ("contract", "contract VARCHAR NO, version VARCHAR NO"),
];

#[test]
fn mg_req_0275_ops_tables_match_schema() {
    let root = temp_root("schema");
    let mut store = OpsStore::open(&database(&root), &FILES, &settings(&root)).unwrap();
    for (table, columns) in CONTRACT {
        let sql = sql!(
            "SELECT string_agg(column_name || ' ' || data_type || ' ' || is_nullable, ', ' \
                   ORDER BY ordinal_position) FROM information_schema.columns \
                   WHERE table_schema = 'ops' AND table_name = ?"
        );
        let name = [SqlValue::Text((*table).to_owned())];
        assert_eq!(query(&mut store, &sql, &name), [*columns], "ops.{table}");
    }
    let tables = strings(
        &mut store,
        &sql!("SELECT count(*) FROM information_schema.tables WHERE table_schema = 'ops'"),
    );
    assert_eq!(tables, ["11"]);
    // The tables of the contract, as `mergus-ops` declares them, are the same.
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
        assert_eq!(listed, *columns);
    }
}

#[test]
fn mg_req_0278_ops_database_location() {
    let root = temp_root("location");
    let of = |ops: serde_json::Value| {
        OpsSettings::of_project(&root, Some(&json!({"name": "sales", "ops": ops}))).dir
    };
    assert_eq!(
        OpsSettings::of_project(&root, None).dir,
        root.join(".mergus/ops")
    );
    assert_eq!(
        OpsSettings::of_project(&root, Some(&json!({"name": "sales"}))).dir,
        root.join(".mergus/ops")
    );
    assert_eq!(
        of(json!({"profile": "local", "location": "lake/ops"})),
        root.join("lake/ops")
    );
    assert_eq!(
        of(json!({"profile": "shared", "location": "/srv/ops"})),
        // An absolute location replaces the root as `Path::join` does, which on Windows keeps
        // the drive of the root.
        root.join(Path::new("/srv/ops"))
    );
    assert_eq!(
        of(json!({"profile": "cloud", "location": "s3://bucket/ops", "catalog": "secret:ops"})),
        root.join(".mergus/ops")
    );

    // The file, the schema, every table and the one contract row are created when missing.
    let local = OpsSettings::of_project(
        &root,
        Some(&json!({"ops": {"profile": "local", "location": "lake/ops"}})),
    );
    let mut store = OpsStore::open(&database(&root), &FILES, &local).unwrap();
    assert!(FILES.exists(&root.join("lake/ops/ops.duckdb")).unwrap());
    assert_eq!(
        strings(
            &mut store,
            &sql!("SELECT contract || ' ' || version FROM contract")
        ),
        ["mergus_ops 1.1.0"]
    );
    drop(store);
    let mut again = OpsStore::open(&database(&root), &FILES, &local).unwrap();
    assert_eq!(
        strings(&mut again, &sql!("SELECT count(*) FROM contract")),
        ["1"]
    );
}

#[test]
fn mg_req_0275_ops_database_of_an_earlier_minor_version_is_upgraded() {
    // A database of `mergus_ops` 1.0.0 lacks the `environment` of `ops.alerts` and
    // `ops.incidents`; opening it appends them and names 1.1.0.
    let root = temp_root("upgrade");
    let mut store = OpsStore::open(&database(&root), &FILES, &settings(&root)).unwrap();
    for sql in [
        sql!("ALTER TABLE alerts DROP COLUMN environment"),
        sql!("ALTER TABLE incidents DROP COLUMN environment"),
    ] {
        store.connection().execute(&sql, &[]).unwrap();
    }
    let sql = sql!("UPDATE contract SET version = '1.0.0'");
    store.connection().execute(&sql, &[]).unwrap();
    drop(store);
    let mut store = OpsStore::open(&database(&root), &FILES, &settings(&root)).unwrap();
    assert_eq!(
        strings(&mut store, &sql!("SELECT version FROM contract")),
        ["1.1.0"]
    );
    let sql = sql!(
        "SELECT column_name FROM information_schema.columns WHERE table_schema = 'ops' \
               AND table_name = 'incidents' ORDER BY ordinal_position DESC LIMIT 1"
    );
    assert_eq!(strings(&mut store, &sql), ["environment"]);
}
