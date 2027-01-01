//! MG-REQ-0813, MG-REQ-0815, MG-REQ-0817, MG-REQ-0818: the quality outputs of a run in the
//! operations, through its journal.

use std::path::Path;

use mergus_ports::{Database, FileSystem, SqlText, sql};
use mergus_sim::{SimFileSystem, WrittenModel};
use serde_json::{Value, json};

use super::ops::{FileOps, run_full};
use super::publish::{lake, publishing};
use super::{ROOT, declare, work, worked};

/// Writes `text` at `path` of the project.
fn write(files: &SimFileSystem, path: &str, text: &str) {
    files
        .write(&Path::new(ROOT).join(path), text.as_bytes())
        .unwrap();
}

/// Writes the gold model `orders` with `columns` and the query `sql`, whose `key` is `id`.
fn orders(files: &SimFileSystem, columns: &[&str], sql: &str) {
    let inputs = ["intermediate.stg_orders"];
    let model = WrittenModel::sql("gold.sales.orders", &inputs, columns, sql).with("key: [id]");
    declare(files, &[model.at("code/models/gold/sales")]);
}

/// Adds `keys` to the `code/project.toml` of the publishing project at `gold`.
fn with_ops(files: &SimFileSystem, gold: &Path, keys: &str) {
    let toml = format!(
        "name = \"sales\"\n[warehouse]\nlocation = \"{}\"\n\
         {keys}",
        gold.display().to_string().replace('\\', "/")
    );
    write(files, "code/project.toml", &toml);
}

/// The `quality` rows of a run: `run_id|model|test|kind|status|failing_rows|measured`.
const QUALITY: SqlText = sql!(
    "SELECT concat_ws('|', run_id, model, test, kind, status, failing_rows, \
     coalesce(CAST(measured AS VARCHAR), 'null')) FROM quality ORDER BY test"
);

/// The monitor rows of `orders`: `run_id|test|status|failing_rows|measured`.
const MONITORS: SqlText = sql!(
    "SELECT concat_ws('|', run_id, test, status, failing_rows, \
     coalesce(CAST(measured AS VARCHAR), 'null')) FROM quality \
     WHERE kind = 'monitor' AND model = 'gold.sales.orders' ORDER BY test"
);

/// The rows of failed tests kept in the work folder, as `model|test|row_number|row`.
fn failing_rows(files: &SimFileSystem) -> Vec<String> {
    let mut rows = Vec::new();
    let mut kept = files.list_dir(&work("failing_rows")).unwrap_or_default();
    kept.sort();
    for file in kept {
        let text = String::from_utf8(files.read(&file).unwrap()).unwrap();
        for line in text.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let text = |key: &str| row[key].as_str().unwrap().to_owned();
            let (model, test) = (text("model"), text("test"));
            rows.push(format!(
                "{model}|{test}|{}|{}",
                row["row_number"], row["row"]
            ));
        }
    }
    rows
}

/// The `profiles` rows.
const PROFILES: SqlText = sql!(
    "SELECT concat_ws('|', model, column_name, scope, row_count, \
     null_count, null_ratio, distinct_count, coalesce(min_value, 'null'), \
     coalesce(max_value, 'null')) FROM profiles ORDER BY model, column_name"
);

/// The `run_id` and `manifest_id` of every run.
const RUNS: SqlText = sql!("SELECT concat_ws('|', run_id, manifest_id) FROM runs ORDER BY run_id");

/// The `quality_result` events of `events`, as `model|test|status|failing_rows`.
fn results(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter(|event| event["type"] == "quality_result")
        .map(|event| {
            format!(
                "{}|{}|{}|{}",
                event["model"].as_str().unwrap(),
                event["test"].as_str().unwrap(),
                event["status"].as_str().unwrap(),
                event["failing_rows"]
            )
        })
        .collect()
}

#[test]
fn mg_req_0813_metrics_stored_when_blocked() {
    let Some((gold, database)) = lake("quality-blocked") else {
        return;
    };
    let files = publishing(&gold);
    let columns = ["id: int32", "shown: {type: int32, required: true}"];
    let sql = "SELECT id, nullif(id, 2) AS shown FROM stg_orders";
    orders(&files, &columns, sql);
    let ops = FileOps::new();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    assert_eq!(outcome.exit, 2, "{outcome:?}");
    let events = outcome.events();
    // MG-REQ-0813.3: one event per test, in order, all before the diagnostic of the block.
    assert_eq!(
        results(&events),
        [
            "gold.sales.orders|key: [id]|passed|0",
            "gold.sales.orders|id: {required: true}|passed|0",
            "gold.sales.orders|shown: {required: true}|failed|1",
        ]
    );
    let last = events
        .iter()
        .rposition(|event| event["type"] == "quality_result")
        .unwrap();
    let blocked = events
        .iter()
        .position(|event| event["code"] == "MG-0660")
        .unwrap();
    assert!(last < blocked, "{outcome:?}");
    // MG-REQ-0813.1, .2, .4: the blocked run keeps one row of kind `test` per event.
    let run_id = events[0]["run_id"].as_str().unwrap();
    assert_eq!(
        ops.strings(&QUALITY),
        [
            format!("{run_id}|gold.sales.orders|id: {{required: true}}|test|passed|0|null"),
            format!("{run_id}|gold.sales.orders|key: [id]|test|passed|0|null"),
            format!("{run_id}|gold.sales.orders|shown: {{required: true}}|test|failed|1|null"),
        ]
    );
    // A blocked run publishes nothing, so no monitor runs (MG-REQ-0817.1).
    assert!(ops.strings(&MONITORS).is_empty());
}

#[test]
fn mg_req_0815_failing_rows_are_sampled() {
    let Some((gold, database)) = lake("quality-sample") else {
        return;
    };
    let files = publishing(&gold);
    let columns = [
        "id: int32",
        "label: string",
        "shown: {type: int32, required: true}",
    ];
    let sql = "SELECT id, 'n' || id AS label, CASE id WHEN 1 THEN 1 END AS shown FROM stg_orders";
    orders(&files, &columns, sql);
    with_ops(&files, &gold, "[operations]\nfailing_rows_sample = 1\n");
    let ops = FileOps::new();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    assert_eq!(outcome.exit, 2, "{outcome:?}");
    // MG-REQ-0815.1, .3: one row, the first by every column with no key; every value is
    // the text DuckDB casts it to. Only the failing row-level test samples (MG-REQ-0815.2).
    let row = json!({"id": "2", "label": "n2", "shown": null});
    assert_eq!(
        failing_rows(&files),
        [format!(
            "gold.sales.orders|shown: {{required: true}}|1|{row}"
        )]
    );
    // The default is 100; 0 stores no sample (MG-REQ-0815.1).
    let test = "shown: {required: true}";
    assert_eq!(
        sample_with(&files, (&gold, &database), "", (M_LABELS, 8)),
        [
            format!(
                "gold.sales.orders|{test}|1|{}",
                json!({"id": "2", "label": "m2", "shown": null})
            ),
            format!(
                "gold.sales.orders|{test}|2|{}",
                json!({"id": "3", "label": "m3", "shown": null})
            ),
        ]
    );
    let keys = "[operations]\nfailing_rows_sample = 0\n";
    assert!(sample_with(&files, (&gold, &database), keys, (O_LABELS, 9)).is_empty());
}

/// `orders` with labels `m<id>`.
const M_LABELS: &str = "SELECT id, 'm' || id AS label, CASE id WHEN 1 THEN 1 END AS shown \
                        FROM stg_orders";

/// `orders` with labels `o<id>`.
const O_LABELS: &str = "SELECT id, 'o' || id AS label, CASE id WHEN 1 THEN 1 END AS shown \
                        FROM stg_orders";

/// The failing rows a run with the random seed `seed` stores with the `[operations]` keys `keys`,
/// `orders` being `sql`, changed so that it computes again.
fn sample_with(
    files: &SimFileSystem,
    (gold, database): (&Path, &dyn Database),
    keys: &str,
    (sql, seed): (&str, u64),
) -> Vec<String> {
    with_ops(files, gold, keys);
    write(files, "code/models/gold/sales/orders.sql", sql);
    let ops = FileOps::new();
    let outcome = run_full(files, &["run", "--json"], (&ops, database), seed);
    assert_eq!(outcome.exit, 2, "{outcome:?}");
    failing_rows(files)
}

/// A journal of an earlier run `run_id` started at `started_at`, published when
/// `published`, with the `quality` rows `rows` of `orders` as `(test, measured)`.
fn earlier(run_id: &str, started_at: &str, published: bool, rows: &[(&str, i64)]) -> String {
    let mut lines = vec![json!({"kind": "event", "data": {
        "type": "run_started", "run_id": run_id, "timestamp": started_at,
        "command": "run", "environment": "prod",
    }})];
    if published {
        lines.push(json!({"kind": "event", "data": {
            "type": "published", "run_id": run_id, "timestamp": started_at,
            "environment": "prod", "manifest_id": format!("m-{run_id}"),
        }}));
    }
    for (test, measured) in rows {
        lines.push(json!({"kind": "quality", "data": {
            "run_id": run_id, "model": "gold.sales.orders", "test": test, "kind": "monitor",
            "status": "passed", "failing_rows": 0, "measured": measured,
            "recorded_at": started_at,
        }}));
    }
    lines.push(json!({"kind": "event", "data": {
        "type": "run_finished", "run_id": run_id, "timestamp": started_at,
        "status": "succeeded", "exit_code": 0, "duration_ms": 1, "retryable": false,
    }}));
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    lines.join("\n") + "\n"
}

/// The monitor rows of `orders` stored by `run_id`, as `test|status|failing_rows|measured`.
fn monitors(ops: &FileOps, run_id: &str) -> Vec<String> {
    let prefix = format!("{run_id}|");
    ops.strings(&MONITORS)
        .iter()
        .filter_map(|row| row.strip_prefix(&prefix).map(str::to_owned))
        .collect()
}

/// Writes the journals of earlier runs of `orders`, which the next run loads first: three
/// published an hour apart with a volume of 100 and a freshness of 3600 seconds, then one
/// with a volume row that published nothing, which is not a publication.
fn history(files: &SimFileSystem) {
    let runs = [
        ("a1", "2026-01-01T00:00:00Z", true),
        ("a2", "2026-01-01T01:00:00Z", true),
        ("a3", "2026-01-01T02:00:00Z", true),
        ("a4", "2026-01-01T03:00:00Z", false),
    ];
    for (run, at, published) in runs {
        let rows: &[(&str, i64)] = if published {
            &[("volume", 100), ("freshness", 3600)]
        } else {
            &[("volume", 100)]
        };
        let text = earlier(run, at, published, rows);
        write(files, &worked(&format!("journal/{run}.jsonl")), &text);
    }
}

// size: one table over its runs, one after the other
#[test]
fn mg_req_0817_volume_and_freshness_monitors() {
    let Some((gold, database)) = lake("quality-monitors") else {
        return;
    };
    let files = publishing(&gold);
    let ops = FileOps::new();
    // MG-REQ-0817.4: with fewer than 3 values of history both monitors are skipped; the
    // freshness monitor has no previous publication, so it measures nothing.
    let first = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    assert_eq!(first.exit, 0, "{first:?}");
    let run_id = first.events()[0]["run_id"].as_str().unwrap().to_owned();
    assert_eq!(
        monitors(&ops, &run_id),
        ["freshness|skipped|0|null", "volume|skipped|0|3"]
    );
    let events = first.events();
    assert!(
        results(&events).contains(&"gold.sales.orders|volume|skipped|0".to_owned()),
        "{first:?}"
    );
    // The run emits `published` once, after every `quality_result`, and ops keeps its
    // manifest, which makes it the previous publication of the next run.
    let published = first.of("published");
    assert_eq!(published.len(), 1, "{first:?}");
    let manifest = published[0]["manifest_id"].as_str().unwrap();
    let at = |kind: &str| events.iter().rposition(|event| event["type"] == kind);
    assert!(at("quality_result") < at("published"), "{first:?}");
    assert_eq!(ops.strings(&RUNS), [format!("{run_id}|{manifest}")]);

    history(&files);
    let second = run_full(&files, &["run", "--json"], (&ops, &database), 8);
    assert_eq!(second.exit, 0, "{second:?}");
    let events = second.events();
    let run_id = events[0]["run_id"].as_str().unwrap().to_owned();
    // MG-REQ-0817.2: 3 is below half the median 100 of the last 10 volumes. MG-REQ-0817.3:
    // the previous publication is the first run, which published a manifest and has a
    // volume row; the simulated clock starts both runs at the same instant, so 0 seconds
    // passed, not above twice the median 3600 of the history.
    assert_eq!(
        monitors(&ops, &run_id),
        ["freshness|passed|0|0", "volume|warned|1|3"]
    );
    let found = results(&events);
    for expected in [
        "gold.sales.orders|volume|warned|1",
        "gold.sales.orders|freshness|passed|0",
    ] {
        assert!(found.contains(&expected.to_owned()), "{second:?}");
    }
    // A monitor never blocks (MG-REQ-0817.4).
    assert!(second.of("diagnostic").is_empty(), "{second:?}");
}

#[test]
fn mg_req_0818_profile_in_same_pass() {
    let Some((gold, database)) = lake("quality-profile") else {
        return;
    };
    let files = publishing(&gold);
    let columns = ["id: int32", "label: string", "gone: int32", "bytes: binary"];
    orders(
        &files,
        &columns,
        "SELECT id, CASE WHEN id > 1 THEN 'x' || id END AS label, \
         CAST(NULL AS INTEGER) AS gone, CAST('ab' AS BLOB) AS bytes FROM stg_orders",
    );
    let ops = FileOps::new();
    let outcome = run_full(&files, &["run", "--json"], (&ops, &database), 7);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(
        ops.strings(&PROFILES),
        [
            "gold.finance.revenue|n|full|1|0|0.0|1|3|3",
            "gold.sales.orders|bytes|full|3|0|0.0|1|null|null",
            "gold.sales.orders|gone|full|3|3|1.0|0|null|null",
            "gold.sales.orders|id|full|3|0|0.0|3|1|3",
            "gold.sales.orders|label|full|3|1|0.3333333333333333|2|x2|x3",
        ]
    );
}
