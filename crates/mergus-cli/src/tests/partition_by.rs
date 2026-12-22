//! MG-REQ-0658: `partition_by` in DuckDB syntax, and its deprecated form.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

use super::{Outcome, PROJECT, ROOT, mergus, project, text};

/// A project whose model `orders` has `value` as its `partition_by`.
fn orders(value: &str) -> SimFileSystem {
    project(&[
        ("project.toml", PROJECT),
        (
            "models/orders.sql",
            "SELECT 1 AS id, TIMESTAMP '2026-01-01' AS sold_at\n",
        ),
        (
            "models/mergus.toml",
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
    let plans = files
        .list_dir(&Path::new(ROOT).join(".mergus/plans"))
        .unwrap();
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
    // MG-REQ-0658.3: both forms give the same plan, periods and fingerprint.
    let deprecated = plan(&orders("\"sold_at:month\""));
    assert_eq!(
        deprecated["steps"][0]["periods"],
        json!([{"start": "2026-11-01T00:00:00Z", "end": "2026-12-01T00:00:00Z"}])
    );
    for value in [
        "\"date_trunc('month', sold_at)\"",
        "\" DATE_Trunc ( 'month' ,sold_at ) \"",
    ] {
        let files = orders(value);
        assert_eq!(plan(&files), deprecated, "{value}");
        let validated = mergus(&files, &["validate", "--json"]);
        assert_eq!(found(&validated, "MG-0641"), [], "{value}");
    }
    let explained = mergus(&orders("\"sold_at:month\""), &["explain", "orders"]);
    assert!(
        explained.stdout.contains("date_trunc('month', sold_at)")
            && !explained.stdout.contains("sold_at:month"),
        "{explained:?}"
    );
    // MG-REQ-0658.1: any other expression is an error that shows the accepted form.
    for value in [
        "\"date_trunc('MONTH', sold_at)\"",
        "\"date_trunc('hour', sold_at)\"",
        "\"date_trunc('month', s.sold_at)\"",
        "\"date_trunc(month, sold_at)\"",
        "\"month(sold_at)\"",
        "\"sold_at\"",
        "\"sold_at:hour\"",
        "\"\"",
        "3",
    ] {
        let outcome = mergus(&orders(value), &["validate", "--json"]);
        assert_eq!(outcome.exit, 1, "{value}: {outcome:?}");
        let errors = found(&outcome, "MG-0640");
        assert_eq!(errors.len(), 1, "{value}: {outcome:?}");
        let (file, line, message) = &errors[0];
        assert_eq!((file.as_str(), *line), ("models/mergus.toml", 5), "{value}");
        assert!(
            message.contains("`date_trunc('<grain>', <column>)`"),
            "{message}"
        );
    }
}

/// A folder file with the deprecated form three times, and text to keep.
const FOLDER: &str = "# partition_by = \"x:day\"\r\n[all]\n  partition_by   =   'sold_at:day' # all\n\
                      [orders]\npartition_by = \"sold_at:month\"\nowner = \"a:day\"\n";

/// A project with [`FOLDER`] and one more deprecated form.
fn deprecated() -> SimFileSystem {
    project(&[
        ("project.toml", PROJECT),
        ("models/orders.sql", "SELECT 1 AS id\n"),
        ("models/mergus.toml", FOLDER),
        ("models/gold/sales/daily.sql", "SELECT 1 AS id\n"),
        (
            "models/gold/sales/mergus.toml",
            "[daily]\npartition_by = \"day:year\"\n",
        ),
    ])
}

#[test]
fn mg_req_0658_2_deprecated_form_warned() {
    let files = deprecated();
    // Once per occurrence, at its line, by the four commands that read the option.
    for args in [
        &["validate", "--json"][..],
        &["plan", "--json"],
        &["run", "--json"],
        &["backfill", "orders", "--from", "2026-01-01", "--json"],
    ] {
        let outcome = mergus(&files, args);
        let warned = found(&outcome, "MG-0641");
        let places: Vec<(&str, u64)> = warned
            .iter()
            .map(|(file, line, _)| (file.as_str(), *line))
            .collect();
        let mut sorted = places.clone();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            [
                ("models/gold/sales/mergus.toml", 2),
                ("models/mergus.toml", 3),
                ("models/mergus.toml", 5)
            ],
            "{args:?}: {outcome:?}"
        );
        let shows = |form: &str| warned.iter().any(|(_, _, message)| message.contains(form));
        assert!(shows("`date_trunc('month', sold_at)`"), "{warned:?}");
        assert!(shows("`orders.partition_by`"), "{warned:?}");
    }
    let validated = mergus(&files, &["validate"]);
    assert_eq!(validated.exit, 0, "{validated:?}");
    assert_eq!(found(&mergus(&files, &["ls", "--json"]), "MG-0641"), []);
}

#[test]
fn mg_req_0658_2_migrate_project_rewrites_the_deprecated_form() {
    let files = deprecated();
    // It rewrites each occurrence and keeps every other byte.
    let changed = json!({"changed": ["models/gold/sales/mergus.toml", "models/mergus.toml"]});
    let dry = mergus(&files, &["migrate", "--project", "--dry-run", "--json"]);
    assert_eq!(dry.events(), std::slice::from_ref(&changed));
    assert_eq!(text(&files, "models/mergus.toml").unwrap(), FOLDER);
    let done = mergus(&files, &["migrate", "--project", "--json"]);
    assert_eq!((done.exit, done.events()), (0, vec![changed]));
    assert_eq!(
        text(&files, "models/mergus.toml").unwrap(),
        FOLDER
            .replace("'sold_at:day'", "\"date_trunc('day', sold_at)\"")
            .replace("sold_at:month", "date_trunc('month', sold_at)")
    );
    let validated = mergus(&files, &["validate", "--json"]);
    assert_eq!(validated.exit, 0, "{validated:?}");
    assert_eq!(found(&validated, "MG-0641"), []);
    let again = mergus(&files, &["migrate", "--project", "--json"]);
    assert_eq!(again.events(), [json!({"changed": []})]);
}
