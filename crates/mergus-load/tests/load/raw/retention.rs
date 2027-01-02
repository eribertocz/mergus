//! Tests of the immutable versions of raw (MG-REQ-0513) and of its retention (MG-REQ-0516).

use std::sync::Arc;
use std::time::Duration;

use arrow::array::{
    ArrayRef, Int64Array, RecordBatch, RecordBatchIterator, StringArray, TimestampMicrosecondArray,
};
use mergus_adapter::{Retention, StorageAdapter as _, VersionRef, WriteMode};
use mergus_load::{
    DEFAULT_RETENTION, LOADS, expire_raw, raw_off_sources, raw_retention, show_retention,
    source_retention,
};
use mergus_project::{ConfigFile, Configuration, Source};
use serde_json::{Value, json};

use super::memory::Memory;
use super::{FIRST_AT, SECOND_AT, ints, load, sales, write_raw};

const DAY: Duration = Duration::from_secs(86_400);

#[cfg(test)]
fn file(path: &str, value: Value) -> ConfigFile {
    ConfigFile {
        path: path.to_owned(),
        canonical: value.to_string(),
        value,
    }
}

#[cfg(test)]
/// A configuration with the sources `sources`, each a name and the JSON of its file.
pub(crate) fn configuration(sources: &[(&str, Value)]) -> Configuration {
    Configuration {
        project: file("code/project.toml", json!({})),
        sources: sources
            .iter()
            .map(|(name, value)| Source {
                name: (*name).to_owned(),
                file: file(&format!("code/sources/{name}.toml"), value.clone()),
            })
            .collect(),
        own_store: None,
        environment: None,
    }
}

#[test]
fn mg_req_0513_loads_are_immutable_versions() {
    let mut raw = Memory::default();
    let first = load(&["sale_id"], "l1", FIRST_AT, sales(&[(1, 10)]), Vec::new());
    let version = write_raw(&mut raw, &first, None).unwrap();
    let second = load(
        &["sale_id"],
        "l2",
        SECOND_AT,
        sales(&[(1, 15), (2, 20)]),
        Vec::new(),
    );
    write_raw(&mut raw, &second, Some(&version)).unwrap();
    let third = load(&["sale_id"], "l3", SECOND_AT, sales(&[(3, 30)]), Vec::new());
    write_raw(&mut raw, &third, Some(&VersionRef::new("2"))).unwrap();
    versions_unchanged(&raw);
    assert!(raw.expired.is_empty());
    expired_by_maintenance(&mut raw);
}

/// Each load is a version of its own; a later load leaves the earlier versions as they were.
#[cfg(test)]
fn versions_unchanged(raw: &Memory) {
    assert_eq!(raw.commits(), 3);
    assert_eq!(ints(&raw.at("raw.sales", 1), "sale_id"), [1]);
    assert_eq!(ints(&raw.at("raw.sales", 2), "sale_id"), [1, 2]);
    assert_eq!(ints(&raw.at("raw.sales__changes", 1), "sale_id"), [1]);
    assert_eq!(ints(&raw.at("raw.sales__changes", 2), "sale_id"), [1, 1, 2]);
    assert_eq!(
        ints(&raw.at("raw.sales__changes", 3), "sale_id"),
        [1, 1, 2, 3]
    );
    // A run only appends to `__changes` and replaces the current table; it never expires.
    assert!(raw.writes.iter().all(|(table, mode)| match mode {
        WriteMode::Append => table == "raw.sales__changes" || table == LOADS,
        _ => table == "raw.sales",
    }));
}

/// Versions are expired by maintenance only, with the default retention.
#[cfg(test)]
fn expired_by_maintenance(raw: &mut Memory) {
    let configuration = configuration(&[("erp", json!({"kind": "database"}))]);
    let live = vec![VersionRef::new("3")];
    expire_raw(raw, &configuration, None, live.clone()).unwrap();
    assert_eq!(
        raw.expired,
        [Retention {
            live,
            rollback_window: 30 * DAY
        }]
    );
}

/// The last complete raw is kept whatever its age, and no older one.
#[test]
fn mg_req_0757_3_the_last_complete_raw_is_not_expired() {
    let mut raw = Memory::default();
    let at = TimestampMicrosecondArray::from(vec![1, 2]).with_timezone("UTC");
    let rows = RecordBatch::try_from_iter([
        (
            "version",
            Arc::new(Int64Array::from(vec![4, 7])) as ArrayRef,
        ),
        ("completed_at", Arc::new(at) as ArrayRef),
        (
            "older_inputs",
            Arc::new(StringArray::from(vec!["[]", "[]"])) as ArrayRef,
        ),
    ])
    .unwrap();
    let schema = rows.schema();
    let rows = Box::new(RecordBatchIterator::new([Ok(rows)], schema));
    raw.write("mergus.complete_raw", WriteMode::Append, rows)
        .unwrap();
    let latest = raw.commit().unwrap();
    let configuration = configuration(&[("erp", json!({"kind": "database"}))]);
    let live = vec![VersionRef::new("3")];
    expire_raw(&mut raw, &configuration, Some(&latest), live).unwrap();
    assert_eq!(
        raw.expired[0].live,
        [VersionRef::new("3"), VersionRef::new("7")]
    );
}

#[test]
fn mg_req_0516_raw_retention_default_and_override() {
    // The default is 30 days of loads.
    assert_eq!(DEFAULT_RETENTION, 30 * DAY);
    let sources = configuration(&[
        ("crm", json!({"kind": "database", "retention": "45 days"})),
        ("erp", json!({"kind": "database"})),
        (
            "hr",
            json!({"kind": "database", "raw": false, "retention": "90 days"}),
        ),
        (
            "web",
            json!({"kind": "files", "location": "data", "retention": "12 hours"}),
        ),
    ]);
    let retention: Vec<Duration> = sources.sources.iter().map(source_retention).collect();
    assert_eq!(
        retention,
        [
            45 * DAY,
            30 * DAY,
            90 * DAY,
            Duration::from_secs(12 * 3_600)
        ]
    );

    // MG-REQ-0516.2: the shared catalog keeps the longest retention of the sources kept in raw.
    assert_eq!(raw_retention(&sources), Some(45 * DAY));
    let mut raw = Memory::default();
    expire_raw(&mut raw, &sources, None, Vec::new()).unwrap();
    assert_eq!(raw.expired[0].rollback_window, 45 * DAY);
    assert_eq!(
        raw_retention(&configuration(&[("erp", json!({"kind": "database"}))])),
        Some(30 * DAY)
    );
    let off = configuration(&[("hr", json!({"kind": "database", "raw": false}))]);
    assert_eq!(raw_retention(&off), None);

    // Only `raw = false` turns raw off.
    assert_eq!(raw_off_sources(&sources), ["hr"]);

    // As `plan` shows it.
    assert_eq!(show_retention(45 * DAY), "45d");
    assert_eq!(show_retention(Duration::from_secs(12 * 3_600)), "12h");
    assert_eq!(show_retention(Duration::from_secs(90 * 60)), "90m");
}
