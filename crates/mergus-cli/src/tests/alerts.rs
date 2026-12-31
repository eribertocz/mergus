//! MG-REQ-1124, MG-REQ-1125: the check of alerts at the end of a run, before
//! `run_finished`, and `[alerts]` in `code/project.toml`.

use mergus_ports::sql;

use super::ops::{FileOps, run_full};
use super::{extended, project, storing};

const STG: &str = "SELECT 1 AS id UNION ALL SELECT 2 AS id";
const BAD: &str = "SELECT CAST('x' AS INTEGER) AS n FROM stg_orders";

#[test]
fn mg_req_1124_alert_check_ends_the_run_before_run_finished() {
    let project_toml = "name = \"sales\"\n[alerts]\nwebhook = { secret = \"hook\" }\n";
    let files = storing(project(&[
        ("code/project.toml", project_toml),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\nowner: staging-team\n",
        ),
        ("code/models/stg_orders.sql", STG),
        (
            "code/models/orders_bad.model.yaml",
            "pauta: 1\nname: intermediate.orders_bad\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_bad.sql}\n\
             columns: {\"n\": int32}\nowner: sales-data\n",
        ),
        ("code/models/orders_bad.sql", BAD),
    ]));
    let ops = FileOps::new();
    let database = extended();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    // The step's SQL fails on a value: exit code 1, which opens `run_failed`.
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    // The webhook's secret resolves to nothing: the event waits, and its warning comes just
    // before `run_finished`.
    let events = outcome.events();
    let warning = &events[events.len() - 2];
    assert_eq!(warning["code"], "MG-1104", "{outcome:?}");
    assert_eq!(warning["severity"], "warning");
    assert_eq!(
        warning["message"],
        "an alert could not be sent: secret not resolved"
    );
    assert_eq!(events[events.len() - 1]["type"], "run_finished");
    // One incident, rooted at the model that failed, recorded in `prod`.
    let rows = ops.strings(&sql!(
        "SELECT a.kind || ' ' || a.model || ' ' || i.environment || ' ' || a.recipients \
         FROM alerts a JOIN incidents i ON i.incident_id = a.alert_id"
    ));
    assert_eq!(
        rows,
        ["run_failed intermediate.orders_bad prod []"],
        "{outcome:?}"
    );
    let code = &outcome.of("diagnostic")[0]["code"];
    let codes = ops.strings(&sql!("SELECT code FROM incidents"));
    assert_eq!(codes, [code.as_str().unwrap()]);
}

#[test]
fn mg_req_1124_alerts_table_is_validated_without_printing_its_value() {
    let cases = [
        ("[alerts]\nsigning_key = { secret = \"key\" }\n", "MG-0305"),
        (
            "[alerts]\nwebhook = \"https://hooks.example.com/x\"\n",
            "MG-0305",
        ),
        // `[alerts]` that is not a table.
        ("alerts = \"https://hooks.example.com/x\"\n", "MG-0305"),
        (
            "[alerts]\nwebhook = { secret = \"hook\" }\nurl = { secret = \"x\" }\n",
            "MG-0304",
        ),
    ];
    for (alerts, code) in cases {
        let project_toml = format!("name = \"sales\"\n{alerts}");
        let files = storing(project(&[
            ("code/project.toml", project_toml.as_str()),
            (
                "code/models/stg_orders.model.yaml",
                "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
                 columns: {id: int32}\nowner: staging-team\n",
            ),
            ("code/models/stg_orders.sql", STG),
        ]));
        let ops = FileOps::new();
        let database = extended();
        let outcome = run_full(&files, &["validate", "--json"], (&ops, &database), 7);
        let codes: Vec<String> = outcome
            .of("diagnostic")
            .iter()
            .map(|event| event["code"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(codes, [code], "{alerts}: {outcome:?}");
        assert!(!outcome.stdout.contains("hooks.example.com"), "{outcome:?}");
        assert!(!outcome.stderr.contains("hooks.example.com"), "{outcome:?}");
    }
}

#[test]
fn mg_req_0183_owner_shown_on_incident() {
    let project_toml = "name = \"sales\"\n[alerts]\nwebhook = { secret = \"hook\" }\n";
    let files = storing(project(&[
        ("code/project.toml", project_toml),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\nowner: staging-team\n",
        ),
        ("code/models/stg_orders.sql", STG),
        (
            "code/models/orders_bad.model.yaml",
            "pauta: 1\nname: intermediate.orders_bad\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_bad.sql}\n\
             columns: {\"n\": int32}\nowner: sales-data\n",
        ),
        ("code/models/orders_bad.sql", BAD),
    ]));
    let ops = FileOps::new();
    let database = extended();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    // The incident rooted at the failed model shows the owner its folder file declares.
    let rows = ops.strings(&sql!("SELECT coalesce(owner, 'NULL') FROM incidents"));
    assert_eq!(rows, ["sales-data"], "{outcome:?}");
}

#[test]
fn mg_req_0183_no_owner_when_none_declared() {
    let project_toml = "name = \"sales\"\n[alerts]\nwebhook = { secret = \"hook\" }\n";
    let files = storing(project(&[
        ("code/project.toml", project_toml),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\nowner: staging-team\n",
        ),
        ("code/models/stg_orders.sql", STG),
        (
            "code/models/orders_bad.model.yaml",
            "pauta: 1\nname: intermediate.orders_bad\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_bad.sql}\n\
             columns: {\"n\": int32}\n",
        ),
        ("code/models/orders_bad.sql", BAD),
    ]));
    let ops = FileOps::new();
    let database = extended();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let rows = ops.strings(&sql!("SELECT coalesce(owner, 'NULL') FROM incidents"));
    assert_eq!(rows, ["NULL"], "{outcome:?}");
}
