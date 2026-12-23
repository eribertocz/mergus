//! MG-REQ-0652: an incremental model computed whole keeps every row of the filter on its
//! period, in SQL and in Python, in `run`, in `backfill` and in a preview.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use super::{gold_project, manifest, model, passes};
use crate::new_rows_run::can_publish;
use crate::polars_run::polars_python;
use crate::support::write;

/// Four events, the first and the last at the ends of the calendar.
const EVENTS: &str = "\
SELECT * FROM (VALUES
    (1, DATE '0001-01-01', TIMESTAMP '0001-01-01 00:00:00'),
    (2, DATE '1969-07-20', TIMESTAMP '1969-07-20 20:17:40'),
    (3, DATE '2026-03-01', TIMESTAMP '2026-03-01 23:59:59.999999'),
    (4, DATE '9999-12-31', TIMESTAMP '9999-12-31 00:00:00')
) AS events(id, day, ts)";

const BY_DAY: &str = "SELECT id, day FROM events WHERE day >= $period_start AND day < $period_end";

const BY_TIME: &str = "SELECT id, ts FROM events WHERE ts >= $period_start AND ts < $period_end";

/// The same filter in a Polars step, on both columns.
const BY_PYTHON: &str = "\
import datetime

import polars as pl


def by_python(events, period_start: datetime.datetime, period_end: datetime.datetime):
    start, end = period_start.replace(tzinfo=None), period_end.replace(tzinfo=None)
    return events.filter(
        (pl.col(\"ts\") >= start)
        & (pl.col(\"ts\") < end)
        & (pl.col(\"day\") >= start)
        & (pl.col(\"day\") < end)
    ).select(\"id\", \"ts\")
";

const OPTIONS: &str = "\
[by_day]
refresh = \"incremental\"
partition_by = \"date_trunc('day', day)\"
lookback = 0

[by_time]
refresh = \"incremental\"
partition_by = \"date_trunc('day', ts)\"
lookback = 0

[by_python]
refresh = \"incremental\"
partition_by = \"date_trunc('day', ts)\"
lookback = 0
";

const MODELS: [&str; 3] = ["by_day", "by_time", "by_python"];

/// Asserts that every table of the current manifest of `root` has the four events.
#[cfg(test)]
fn every_row(root: &Path, command: &[&str]) {
    let published = manifest(root);
    let mut rows: Vec<_> = published
        .tables
        .iter()
        .map(|it| (it.name.as_str(), it.row_count))
        .collect();
    rows.sort_unstable();
    let all = Some(4);
    assert_eq!(
        rows,
        [
            ("gold.sales.by_day", all),
            ("gold.sales.by_python", all),
            ("gold.sales.by_time", all)
        ],
        "{command:?}"
    );
}

#[test]
fn mg_req_0652_a_model_computed_whole_keeps_every_row() {
    if !can_publish() {
        return;
    }
    let models = [
        ("events.sql", EVENTS),
        ("gold/sales/by_day.sql", BY_DAY),
        ("gold/sales/by_time.sql", BY_TIME),
        ("gold/sales/by_python.py", BY_PYTHON),
        ("gold/sales/mergus.toml", OPTIONS),
    ];
    let root = gold_project("whole-periods", &models);
    let ossie = root.join("ossie").join("shop.yaml");
    let text = String::from_utf8(RealFileSystem.read(&ossie).unwrap()).unwrap();
    write(
        &ossie,
        &text
            .replace("name: a\n", "name: by_day\n")
            .replace("sales.a\n", "sales.by_day\n"),
    );
    let Some(interpreter) = polars_python(&root) else {
        return;
    };
    let toml = root.join("project.toml");
    let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    write(
        &toml,
        &format!("{text}\n[python]\ninterpreter = '{interpreter}'\n"),
    );
    for name in MODELS {
        let events = passes(&root, &["preview", name, "--json"]);
        let preview = &events.last().unwrap()["result"]["preview"];
        assert_eq!(preview["row_count"], 4, "{name}: {preview}");
        let shown = |parameter: &str| -> Value {
            let used = preview["parameters"].as_array().unwrap();
            let found = used.iter().find(|used| used["name"] == parameter);
            serde_json::from_str(found.unwrap()["value"].as_str().unwrap()).unwrap()
        };
        assert_eq!(shown("period_start"), "0001-01-01T00:00:00.000Z", "{name}");
        assert_eq!(shown("period_end"), "9999-12-31T23:59:59.999999Z", "{name}");
    }
    passes(&root, &["run", "--json"]);
    every_row(&root, &["run"]);
    // The code changes, so that the backfill computes each model again.
    for name in MODELS {
        let file = match name {
            "by_python" => model(&root, "gold/sales/by_python.py"),
            name => model(&root, &format!("gold/sales/{name}.sql")),
        };
        let text = String::from_utf8(RealFileSystem.read(&file).unwrap()).unwrap();
        write(
            &file,
            &text
                .replace("id", "id AS id")
                .replace("\"id AS id\"", "pl.col(\"id\")"),
        );
        let command = ["backfill", name, "--from", "2026-01-01", "--json"];
        let events = passes(&root, &command);
        let computed = events
            .iter()
            .any(|it| it["type"] == "step_finished" && it["model"] == name && it["rows"] == 4);
        assert!(computed, "{name}: {events:#?}");
        every_row(&root, &command);
    }
}
