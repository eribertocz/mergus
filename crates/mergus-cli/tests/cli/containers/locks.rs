//! What the SQL of a model may not do when the catalog of the store is in a real PostgreSQL
//! (MG-REQ-0606): no function of DuckDB takes its query to the server.

use serde_json::Value;

use super::store::{database, done, ids, in_postgresql, mergus, project, psql};
use crate::support::write;

/// The ways out by the server, with `<lake>` its connection, each with the rule that refuses it.
const ATTACKS: [(&str, &str); 13] = [
    (
        "T203",
        "SELECT * FROM postgres_query('mergus_store', 'SELECT 1')",
    ),
    (
        "T203",
        "SELECT * FROM postgres_query('__ducklake_metadata_mergus_store', 'SELECT 1')",
    ),
    (
        "T203",
        "SELECT * FROM postgres_scan('<lake>', 'warehouse', 'ducklake_table')",
    ),
    (
        "T203",
        "SELECT * FROM postgres_scan_pushdown('<lake>', 'warehouse', 'ducklake_table')",
    ),
    (
        "T202",
        "CALL postgres_execute('__ducklake_metadata_mergus_store', 'DROP TABLE t')",
    ),
    ("T202", "CALL postgres_attach('<lake>')"),
    ("T202", "ATTACH '<lake>' AS other (TYPE postgres)"),
    ("T202", "COPY (SELECT 1) TO 'postgres:<lake>'"),
    (
        "T203",
        "SELECT * FROM __ducklake_metadata_mergus_store.warehouse.ducklake_table",
    ),
    ("T203", "SELECT * FROM warehouse.ducklake_table"),
    ("T203", "SELECT * FROM operations.runs"),
    ("T203", "SELECT * FROM pg_catalog.pg_class"),
    ("T203", "SELECT * FROM duckdb_secrets()"),
];

#[test]
fn mg_req_0606_model_sql_never_reaches_the_server_of_the_catalog() {
    let root = project("store-locks");
    let Some(lake) = database(&root, "mergus_e2e_locks") else {
        return;
    };
    let lake = lake.as_str();
    in_postgresql(&root, "sales", &root.with_file_name("data of the locks"));
    done(&root, lake, &["run"]);
    let versions = "SELECT max(snapshot_id) FROM warehouse.ducklake_snapshot";
    let before = psql(&root, lake, versions);
    for (at, (_, sql)) in ATTACKS.iter().enumerate() {
        let declared = format!(
            "pauta: 1\nname: intermediate.a{at}\ninputs: {{codes: raw.seed__codes}}\n\
             code: {{duckdb: a{at}.sql}}\ncolumns: {{id: int64}}\n"
        );
        let models = root.join("code/models");
        write(&models.join(format!("a{at}.model.yaml")), &declared);
        write(
            &models.join(format!("a{at}.sql")),
            &sql.replace("<lake>", "host=localhost dbname=mergus_e2e_locks"),
        );
    }
    for command in ["validate", "run"] {
        let (code, printed) = mergus(&root, lake, &[command, "--json"]);
        assert_eq!(code, Some(1), "{command}: {printed}");
        let events: Vec<Value> = printed
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        for (at, (rule, sql)) in ATTACKS.iter().enumerate() {
            let file = format!("code/models/a{at}.sql");
            let own = events
                .iter()
                .find(|event| event["location"]["file"] == file.as_str());
            let own = own.unwrap_or_else(|| panic!("{command} accepts {sql}: {printed}"));
            assert_eq!(own["rule"], *rule, "{sql}: {own}");
        }
    }
    assert_eq!(psql(&root, lake, versions), before);
    for at in 0..ATTACKS.len() {
        write(
            &root.join(format!("code/models/a{at}.sql")),
            "SELECT id FROM codes\n",
        );
    }
    done(&root, lake, &["run"]);
    assert_eq!(ids(&root, lake), ["7", "8"]);
}
