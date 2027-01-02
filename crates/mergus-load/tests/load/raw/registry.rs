//! Tests of the marks of the loads, `mergus.loads` (MG-REQ-0514, MG-REQ-0542).

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::DataType;
use mergus_adapter::VersionRef;
use mergus_load::{LOADS, RawError, RawLoad, Watermarks, load_raw, new_load_id, table_loads};
use mergus_ports::Timestamp;
use mergus_sim::{ClockFaults, SimClock, SimRandom};

use super::memory::Memory;
use super::{FIRST_AT, SECOND_AT, ints, load, sales, texts, times, utc};

/// 1.25 s, in microseconds: how long each load of these tests takes.
const TOOK: i64 = 1_250_000;

#[cfg(test)]
/// A clock at `micros` microseconds since the epoch.
pub(super) fn clock_at(micros: i64) -> SimClock {
    SimClock::new(
        1,
        Timestamp::from_unix_nanos(i128::from(micros) * 1_000),
        ClockFaults::default(),
    )
}

#[cfg(test)]
pub(super) fn marks(before: Option<&str>, after: Option<&str>) -> Watermarks {
    Watermarks {
        before: before.map(str::to_owned),
        after: after.map(str::to_owned),
        deletes_checked_at: None,
    }
}

#[cfg(test)]
/// A load of the incremental table `sales`, keyed by `sale_id`.
pub(super) fn incremental(id: &str, at: i64, rows: RecordBatch) -> RawLoad {
    let mut load = load(&["sale_id"], id, at, rows, Vec::new());
    load.table.incremental = Some("sold_at".to_owned());
    load
}

#[cfg(test)]
pub(super) fn optional_texts(batch: &RecordBatch, column: &str) -> Vec<Option<String>> {
    let column = batch.column_by_name(column).unwrap().as_string::<i32>();
    column
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

#[test]
fn mg_req_0514_every_load_registered() {
    let mut store = Memory::default();
    let first = incremental("l1", FIRST_AT, sales(&[(1, 10), (2, 20)]));
    let clock = clock_at(FIRST_AT + TOOK);
    let after_first = marks(None, Some("2026-01-01 00:00:00.000002"));
    let version = load_raw((&mut store, None), &clock, &first, None, &after_first).unwrap();
    let second = incremental("l2", SECOND_AT, sales(&[(3, 30)]));
    let clock = clock_at(SECOND_AT + TOOK);
    let after_second = marks(
        Some("2026-01-01 00:00:00.000002"),
        Some("2026-01-01 00:00:00.000003"),
    );
    let version = load_raw(
        (&mut store, None),
        &clock,
        &second,
        Some(&version),
        &after_second,
    )
    .unwrap();

    // MG-REQ-0514.1: a load refused with MG-0504 is recorded as failed, with 0 rows and its
    // watermark unchanged.
    let twice = incremental("l3", SECOND_AT, sales(&[(5, 1), (5, 2)]));
    let refused = marks(Some("2026-01-01 00:00:00.000003"), Some("ignored"));
    let error = load_raw((&mut store, None), &clock, &twice, Some(&version), &refused);
    assert!(
        matches!(error, Err(RawError::RepeatedKey { .. })),
        "{error:?}"
    );
    assert_eq!(store.commits(), 3);
    assert_three_loads(&store.latest(LOADS));
    mark_with_its_rows(&mut store);
}

/// The rows of `mergus.loads` after a full load, an incremental one and one refused with
/// MG-0504.
#[cfg(test)]
fn assert_three_loads(loads: &RecordBatch) {
    assert_loads_schema(loads);
    assert_eq!(texts(loads, "load_id"), ["l1", "l2", "l3"]);
    assert_eq!(texts(loads, "connection"), ["erp", "erp", "erp"]);
    assert_eq!(texts(loads, "table"), ["sales", "sales", "sales"]);
    assert_eq!(texts(loads, "mode"), ["full", "incremental", "incremental"]);
    assert_eq!(ints(loads, "rows"), [2, 1, 0]);
    assert_eq!(
        optional_texts(loads, "watermark_before"),
        [
            None,
            Some("2026-01-01 00:00:00.000002".to_owned()),
            Some("2026-01-01 00:00:00.000003".to_owned())
        ]
    );
    assert_eq!(
        optional_texts(loads, "watermark_after"),
        [
            Some("2026-01-01 00:00:00.000002".to_owned()),
            Some("2026-01-01 00:00:00.000003".to_owned()),
            Some("2026-01-01 00:00:00.000003".to_owned())
        ]
    );
    assert_eq!(
        times(loads, "started_at"),
        [Some(FIRST_AT), Some(SECOND_AT), Some(SECOND_AT)]
    );
    assert_eq!(ints(loads, "duration_ms"), [1_250, 1_250, 1_250]);
    assert_eq!(texts(loads, "result"), ["ok", "ok", "failed"]);
    assert_eq!(
        optional_texts(loads, "error_code"),
        [None, None, Some("MG-0504".to_owned())]
    );
}

/// MG-REQ-0514: the columns of `mergus.loads`, in order, with their types; `deletes_checked_at`
/// is MG-REQ-0415.3's.
#[cfg(test)]
fn assert_loads_schema(loads: &RecordBatch) {
    let schema = loads.schema();
    let columns: Vec<(&str, DataType)> = schema
        .fields()
        .iter()
        .map(|field| (field.name().as_str(), field.data_type().clone()))
        .collect();
    assert_eq!(
        columns,
        [
            ("load_id", DataType::Utf8),
            ("connection", DataType::Utf8),
            ("table", DataType::Utf8),
            ("mode", DataType::Utf8),
            ("rows", DataType::Int64),
            ("watermark_before", DataType::Utf8),
            ("watermark_after", DataType::Utf8),
            ("started_at", utc()),
            ("duration_ms", DataType::Int64),
            ("result", DataType::Utf8),
            ("error_code", DataType::Utf8),
            ("deletes_checked_at", utc()),
        ]
    );
}

/// MG-REQ-0542.1: a load whose commit fails leaves neither its rows nor its mark, and the next
/// load starts from the last recorded `watermark_after`.
#[cfg(test)]
fn mark_with_its_rows(store: &mut Memory) {
    let last = |store: &Memory, table: &str| {
        let version = VersionRef::new(store.commits().to_string());
        let loads = table_loads(store, &version, "erp", table).unwrap();
        loads.last.and_then(|last| last.watermark_after)
    };
    let mark = Some("2026-01-01 00:00:00.000003".to_owned());
    assert_eq!(last(store, "sales"), mark);

    store.fail_commits = true;
    let lost = incremental("l4", SECOND_AT, sales(&[(6, 60)]));
    let next = marks(mark.as_deref(), Some("2026-01-01 00:00:00.000006"));
    let clock = clock_at(SECOND_AT + TOOK);
    let version = VersionRef::new("3");
    let error = load_raw((store, None), &clock, &lost, Some(&version), &next).unwrap_err();
    assert_eq!(error.code(), Some("MG-0506"), "{error:?}");
    assert_eq!(store.commits(), 3);
    assert_eq!(last(store, "sales"), mark);
    assert_eq!(last(store, "other"), None);
}

/// The last load is the greatest `started_at`, then the greatest `load_id`, not the last row
/// read.
#[test]
fn mg_req_0514_the_last_load_ignores_read_order() {
    let mut store = Memory::default();
    let mut version = None;
    for (id, at, mark) in [
        ("0b", SECOND_AT, "newest"),
        ("0a", SECOND_AT, "same time, smaller id"),
        ("0c", FIRST_AT, "oldest"),
    ] {
        let load = incremental(id, at, sales(&[(1, 10)]));
        let (clock, marks) = (clock_at(at), marks(None, Some(mark)));
        let done = load_raw((&mut store, None), &clock, &load, version.as_ref(), &marks);
        version = Some(done.unwrap());
    }
    let loads = table_loads(&store, &version.unwrap(), "erp", "sales").unwrap();
    let last = loads.last.unwrap();
    assert_eq!(last.watermark_after.as_deref(), Some("newest"));
}

#[test]
fn mg_req_0514_load_id_is_a_uuid_v7() {
    let clock = clock_at(FIRST_AT);
    let random = SimRandom::new(3);
    let id = new_load_id(&clock, &random);
    assert_eq!(id.len(), 36, "{id}");
    let parts: Vec<&str> = id.split('-').collect();
    assert_eq!(
        parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
        [8, 4, 4, 4, 12]
    );
    assert!(
        id.chars()
            .all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)),
        "{id}"
    );
    // The first 48 bits are the milliseconds since the epoch, then version 7 and variant 10.
    let millis = u64::try_from(FIRST_AT / 1_000).unwrap();
    assert_eq!(
        format!("{}{}", parts[0], parts[1]),
        format!("{millis:012x}")
    );
    assert!(parts[2].starts_with('7'), "{id}");
    assert!(matches!(&parts[3][..1], "8" | "9" | "a" | "b"), "{id}");
    assert_ne!(new_load_id(&clock, &random), id);
}

#[test]
fn mg_req_0514_rows_of_every_batch_are_counted() {
    let mut store = Memory::default();
    let mut extraction = load(&[], "l1", FIRST_AT, sales(&[(1, 10)]), Vec::new());
    extraction.rows.push(sales(&[(2, 20), (3, 30)]));
    let (clock, marks) = (clock_at(FIRST_AT), marks(None, None));
    load_raw((&mut store, None), &clock, &extraction, None, &marks).unwrap();
    let loads = store.latest(LOADS);
    assert_eq!(ints(&loads, "rows"), [3]);
    assert_eq!(optional_texts(&loads, "watermark_before"), [None]);
}
