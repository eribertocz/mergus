//! MG-REQ-0658: `partition_by` in DuckDB syntax.

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::Value;

use super::{Outcome, PROJECT, mergus, project, work};

/// A project whose model `orders` has `value` as its `partition_by`.
fn orders(value: &str) -> SimFileSystem {
    project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/orders.sql",
            "SELECT 1 AS id, TIMESTAMP '2026-01-01' AS sold_at\n",
        ),
        (
            "code/models/mergus.toml",
            &format!(
                "# periods\n[orders]\nrefresh = \"incremental\"\nlookback = 1\npartition_by = {value}\n"
            ),
        ),
    ])
}

/// The plan `mergus plan` writes for `files`, without what names the run.
fn plan(files: &SimFileSystem) -> Value {
    let outcome = mergus(files, &["plan", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let plans = files.list_dir(&work("plans")).unwrap();
    serde_json::from_slice(&files.read(&plans[0]).unwrap()).unwrap()
}

/// The file, the line and the message of each diagnostic `code` of `outcome`.
fn found(outcome: &Outcome, code: &str) -> Vec<(String, u64, String)> {
    let events = outcome.of("diagnostic");
    let events = events.iter().filter(|event| event["code"] == code);
    events
        .map(|event| {
            let location = &event["location"];
            (
                location["file"].as_str().unwrap().to_owned(),
                location["line"].as_u64().unwrap(),
                event["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn mg_req_0658_partition_by_in_duckdb_syntax() {
    // Spaces and case of the function change neither the plan nor the fingerprint. It names no
    // period until the affected ones are known (MG-REQ-0652.2).
    let plain = plan(&orders("\"date_trunc('month', sold_at)\""));
    assert_eq!(plain["steps"][0].get("periods"), None);
    let spaced = orders("\" DATE_Trunc ( 'month' ,sold_at ) \"");
    assert_eq!(plan(&spaced), plain);
    let explained = mergus(&spaced, &["explain", "orders"]);
    assert!(
        explained.stdout.contains("date_trunc('month', sold_at)"),
        "{explained:?}"
    );
    // MG-REQ-0658.1, MG-REQ-1546.1: any other expression, that of former versions too, is an
    // error that shows the accepted form.
    for value in [
        "\"date_trunc('MONTH', sold_at)\"",
        "\"date_trunc('hour', sold_at)\"",
        "\"date_trunc('month', s.sold_at)\"",
        "\"date_trunc(month, sold_at)\"",
        "\"month(sold_at)\"",
        "\"sold_at\"",
        "\"sold_at:month\"",
        "\"sold_at:hour\"",
        "\"\"",
        "3",
    ] {
        let outcome = mergus(&orders(value), &["validate", "--json"]);
        assert_eq!(outcome.exit, 1, "{value}: {outcome:?}");
        let errors = found(&outcome, "MG-0640");
        assert_eq!(errors.len(), 1, "{value}: {outcome:?}");
        let (file, line, message) = &errors[0];
        assert_eq!(
            (file.as_str(), *line),
            ("code/models/mergus.toml", 5),
            "{value}"
        );
        assert!(
            message.contains("`date_trunc('<grain>', <column>)`"),
            "{message}"
        );
    }
}
