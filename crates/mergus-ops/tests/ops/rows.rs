//! The rows of a journal as the ops tables hold them (MG-REQ-0275, MG-REQ-1102), and the
//! history of the monitors read back from them (MG-REQ-0817).

#[cfg(test)]
use crate::common;

use common::{
    FILES, NOW, RUN, database, event, finalize, finished, reopen, settings, started, strings,
    temp_root,
};
use mergus_ops::{Journal, LineKind, MonitorHistory, OpsError, monitor_history, prepare};
use mergus_ports::{Timestamp, sql};
use serde_json::{Value, json};

const AT: &str = "2026-11-22T10:00:00.000Z";

/// The row of `ops.quality` of the monitor `test` of `model`.
#[cfg(test)]
fn monitor(model: &str, test: &str, measured: i64) -> Value {
    json!({"run_id": RUN, "model": model, "test": test, "kind": "monitor", "status": "passed",
        "failing_rows": null, "measured": measured, "recorded_at": AT})
}

/// The row of `ops.profiles` of a column with one null in four rows.
#[cfg(test)]
fn profile() -> Value {
    json!({"run_id": RUN, "model": "orders", "column_name": "note", "scope": "full",
        "row_count": 4, "null_count": 1, "null_ratio": 0.25, "distinct_count": 2,
        "min_value": null, "max_value": null, "recorded_at": AT})
}

#[test]
fn mg_req_0817_the_monitor_history_is_read_from_the_ops_tables() {
    let root = temp_root("history");
    let settings = settings(&root);
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    let manifest = json!({"manifest_id": "m_1"});
    for (kind, data) in [
        (LineKind::Event, started(RUN, AT)),
        (LineKind::Quality, monitor("orders", "volume", 40)),
        (LineKind::Quality, monitor("orders", "freshness", 60)),
        (LineKind::Quality, monitor("refunds", "volume", 7)),
        (LineKind::Profile, profile()),
        (LineKind::Event, event(RUN, "published", 5, AT, manifest)),
    ] {
        journal.append(kind, &data).unwrap();
    }
    let end = finished(RUN, AT, 0);
    finalize(
        &root,
        &settings,
        journal,
        &end,
        Timestamp::from_unix_nanos(NOW),
    );
    let read = |model: &str| {
        let at = "2026-11-22T10:01:30.000Z";
        monitor_history(&database(&root), &FILES, &settings, model, at).unwrap()
    };
    let expected = MonitorHistory {
        volume: vec![40],
        freshness: vec![60],
        since_publication: Some(90),
    };
    assert_eq!(read("orders"), expected);
    assert_eq!(read("other"), MonitorHistory::default());
    let ratio = sql!("SELECT null_ratio FROM profiles");
    assert_eq!(strings(&mut reopen(&root), &ratio), ["0.25"]);
}

#[test]
fn mg_req_1102_a_row_without_a_required_value_is_refused() {
    let failing = json!({"run_id": RUN, "model": "orders", "test": "unique(id)",
        "row_number": 1, "row": null, "recorded_at": AT});
    let mut unnamed = profile();
    unnamed["model"] = Value::Null;
    for (kind, row, missing) in [
        (
            LineKind::Profile,
            unnamed,
            "`ops.profiles` has no valid `model`",
        ),
        (
            LineKind::FailingRow,
            failing,
            "`ops.failing_rows` has no valid `row`",
        ),
    ] {
        let root = temp_root("required");
        let settings = settings(&root);
        let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
        journal.append(LineKind::Event, &started(RUN, AT)).unwrap();
        journal.append(kind, &row).unwrap();
        let pending = [(LineKind::Event, finished(RUN, AT, 0))];
        let refused = prepare(
            &database(&root),
            &FILES,
            &settings,
            journal.path(),
            &pending,
            Timestamp::from_unix_nanos(NOW),
        );
        let Err(OpsError::Journal { reason, .. }) = refused.map(|_| ()) else {
            panic!("{missing}: the row was written");
        };
        assert!(reason.to_string().contains(missing), "{reason}");
    }
}
