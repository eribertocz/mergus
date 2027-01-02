//! Two-tier retention (MG-REQ-1104).

#[cfg(test)]
use crate::common;

use common::{
    DAY, FILES, NOW, RUN, clock, database, finalize, finished, query, settings_with, started, step,
    strings, temp_root,
};
use mergus_ops::{
    Journal, LineKind, OpsSettings, OpsStore, Retention, load_incident, recover, rfc3339,
};
use mergus_ports::{FileSystem, SqlValue, Timestamp, sql};
use serde_json::json;

const OLD: &str = "0af7651916cd43dd8448eb211c80319c";

#[cfg(test)]
/// The time `days` days before `NOW`, as RFC 3339.
fn ago(days: i128) -> String {
    rfc3339(Timestamp::from_unix_nanos(NOW - days * DAY))
}

#[cfg(test)]
/// Opens the operations of `settings` again.
fn reopen(settings: &OpsSettings) -> OpsStore {
    OpsStore::open(&database(), &FILES, settings, &clock()).unwrap()
}

#[cfg(test)]
/// A run 40 days ago, with a step, a passed, a failed and a warned test, an open and a resolved
/// incident, and its log file; loaded as a journal left behind.
fn old_run(settings: &OpsSettings) {
    let at = ago(40);
    let mut old = Journal::create(&FILES, settings, OLD, None).unwrap();
    old.append(LineKind::Event, &started(OLD, &at)).unwrap();
    old.append(LineKind::Step, &step(OLD, "orders", 5, &at))
        .unwrap();
    for (test, status) in [
        ("not_null", "passed"),
        ("unique", "failed"),
        ("fresh", "warned"),
    ] {
        let row = json!({"run_id": OLD, "model": "orders", "test": test, "kind": "test",
            "status": status, "failing_rows": null, "measured": null, "recorded_at": at});
        old.append(LineKind::Quality, &row).unwrap();
    }
    let failing = json!({"run_id": OLD, "model": "orders", "test": "unique", "row": {"id": 1}});
    old.append(LineKind::FailingRow, &failing).unwrap();
    let open = load_incident(OLD, "disk full", &["runs".to_owned()], &at);
    old.append(LineKind::Incident, &open).unwrap();
    let mut resolved = open.clone();
    resolved["incident_id"] = json!("resolved");
    resolved["state"] = json!("resolved");
    old.append(LineKind::Incident, &resolved).unwrap();
    old.append(LineKind::Event, &finished(OLD, &at, 0)).unwrap();
    drop(old.close());
    FILES
        .create_dir_all(settings.log(OLD).parent().unwrap())
        .unwrap();
    FILES.write(&settings.log(OLD), b"{}\n").unwrap();
    recover(&database(), &FILES, settings, RUN, &clock()).unwrap();
    // Two summary rows of the whole project: 14 months old, and 12 months old.
    let mut store = reopen(settings);
    let sql = sql!(
        "INSERT INTO {into} VALUES \
               (CAST(? AS DATE), '*', 1, 1, 1, 1, 0, 0, 0), (CAST(? AS DATE), '*', 1, 1, 1, 1, 0, 0, 0)",
        into = common::table("daily_summary")
    );
    let days = [
        SqlValue::Text(ago(14 * 31)[..10].to_owned()),
        SqlValue::Text(ago(12 * 30)[..10].to_owned()),
    ];
    store.execute(&sql, &days).unwrap();
}

/// The failing rows of a run are detail, which goes with it.
#[test]
fn mg_req_1104_failing_rows_expire_with_their_run() {
    let root = temp_root("retention-failing");
    let settings = settings_with(&root, Some(&json!({"operations": {}})));
    old_run(&settings);
    let failing = || FILES.list_dir(&settings.failing_rows()).unwrap().len();
    assert_eq!(failing(), 1);
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    let start = started(RUN, &ago(0));
    journal.append(LineKind::Event, &start).unwrap();
    let now = Timestamp::from_unix_nanos(NOW);
    let expired = finalize(&settings, journal, &finished(RUN, &ago(0), 0), now);
    assert_eq!((expired, failing()), (vec![OLD.to_owned()], 0));
}

#[test]
fn mg_req_1104_ops_retention_tiers() {
    let root = temp_root("retention");
    let ops = json!({"operations": {}});
    let settings = settings_with(&root, Some(&ops));
    assert_eq!(settings.retention, Some(Retention::default()));
    assert_eq!(
        Retention::default(),
        Retention {
            detail_days: 30,
            summary_months: 13
        }
    );
    old_run(&settings);

    // A run today: its finalizer applies retention.
    let mut journal = Journal::create(&FILES, &settings, RUN, None).unwrap();
    journal
        .append(LineKind::Event, &started(RUN, &ago(0)))
        .unwrap();
    journal
        .append(LineKind::Step, &step(RUN, "orders", 1, &ago(0)))
        .unwrap();
    let now = Timestamp::from_unix_nanos(NOW);
    let expired = finalize(&settings, journal, &finished(RUN, &ago(0), 0), now);
    assert_eq!(expired, [OLD]);
    assert!(!FILES.exists(&settings.log(OLD)).unwrap());

    let mut store = reopen(&settings);
    let summary = sql!(
        "SELECT model || ' ' || runs || ' ' || succeeded || ' ' || duration_ms || ' ' \
                   || \"rows\" || ' ' || tests_passed || ' ' || tests_warned || ' ' || tests_failed \
                   FROM daily_summary WHERE day = CAST(? AS DATE) ORDER BY model"
    );
    let day = [SqlValue::Text(ago(40)[..10].to_owned())];
    assert_eq!(
        query(&mut store, &summary, &day),
        ["* 1 1 1500 5 1 1 1", "orders 1 1 20 5 1 1 1"]
    );
    for (rows, expected) in [
        (sql!("SELECT run_id FROM runs"), RUN),
        (sql!("SELECT count(*) FROM steps"), "1"),
        (sql!("SELECT count(*) FROM quality"), "0"),
        // The open incident stays; the resolved one goes.
        (sql!("SELECT state FROM incidents"), "open"),
        // Summary rows more than 13 months old go.
        (sql!("SELECT count(*) FROM daily_summary"), "3"),
    ] {
        assert_eq!(strings(&mut store, &rows), [expected], "{rows}");
    }
}

#[cfg(test)]
/// Leaves the journal of a run of 10 days ago, then finalizes a run today with `settings`;
/// returns the runs retention removed.
fn ten_days_later(settings: &OpsSettings) -> Vec<String> {
    let mut old = Journal::create(&FILES, settings, OLD, None).unwrap();
    old.append(LineKind::Event, &started(OLD, &ago(10)))
        .unwrap();
    old.append(LineKind::Event, &finished(OLD, &ago(10), 1))
        .unwrap();
    drop(old.close());
    recover(&database(), &FILES, settings, RUN, &clock()).unwrap();
    let mut journal = Journal::create(&FILES, settings, RUN, None).unwrap();
    journal
        .append(LineKind::Event, &started(RUN, &ago(0)))
        .unwrap();
    let now = Timestamp::from_unix_nanos(NOW);
    finalize(settings, journal, &finished(RUN, &ago(0), 0), now)
}

#[test]
fn mg_req_1104_retention_is_configurable() {
    let root = temp_root("retention-keys");
    let keys = json!({"operations": {"detail_days": 7, "summary_months": 2}});
    let custom = settings_with(&root, Some(&keys));
    let expected = Retention {
        detail_days: 7,
        summary_months: 2,
    };
    assert_eq!(custom.retention, Some(expected));
    // A run 10 days ago is detail no longer after 7 days.
    assert_eq!(ten_days_later(&custom), [OLD]);
    let mut store = reopen(&custom);
    let summary = sql!("SELECT model || ' ' || runs || ' ' || succeeded FROM daily_summary");
    assert_eq!(strings(&mut store, &summary), ["* 1 0"]);
}

#[test]
fn mg_req_1104_invalid_retention_expires_nothing() {
    for value in [json!(0), json!(4000), json!("30"), json!(1.5)] {
        let root = temp_root("retention-invalid");
        let keys = json!({"operations": {"detail_days": value}});
        let invalid = settings_with(&root, Some(&keys));
        assert_eq!(invalid.retention, None, "{value}");
        // The journals are loaded, and nothing is expired or summarized.
        assert_eq!(ten_days_later(&invalid), Vec::<String>::new());
        let mut store = reopen(&invalid);
        assert_eq!(
            strings(&mut store, &sql!("SELECT count(*) FROM runs")),
            ["2"]
        );
        assert_eq!(
            strings(&mut store, &sql!("SELECT count(*) FROM daily_summary")),
            ["0"]
        );
    }
    let root = temp_root("retention-invalid");
    let valid = settings_with(&root, None);
    assert_eq!(valid.clone().without_retention().retention, None);
}
