//! The members of a manifest and its table entries that a publication computes:
//! `data_token` (MG-REQ-0251), `readable_until` (MG-REQ-0255) and `freshness`
//! (MG-REQ-0259).

#[cfg(test)]
use crate::common;

use std::path::Path;
use std::time::Duration;

use common::{manifest, manifest_id, table};
use mergus_catalog::{
    CatalogStore, DEFAULT_ROLLBACK_WINDOW, FreshnessError, TableData, TokenError, data_token,
    freshness, parse_rfc3339, readable_until, rfc3339, seal, stale_at,
};
use mergus_contracts::generated::mergus_manifest_v1::{Freshness, HealthStatus, TableLevel};
use mergus_ports::Timestamp;
use mergus_sim::SimFileSystem;
use serde_json::Value;

const SECOND: i128 = 1_000_000_000;
const HOUR: i128 = 3_600 * SECOND;

/// 2026-11-29T12:00:00Z, and `nanos` more.
fn noon(nanos: i128) -> Timestamp {
    Timestamp::from_unix_nanos(1_795_953_600 * SECOND + nanos)
}

#[test]
fn mg_req_0251_data_token_changes_only_with_data() {
    let first = manifest_id('1');
    let second = manifest_id('2');
    // Levels A, A-ext and B: the native version at which the table last changed, the same
    // in every manifest until the table changes again.
    for level in [TableLevel::A, TableLevel::AExt, TableLevel::B] {
        let token = |version| data_token(level, TableData::ChangedAt(version), &second);
        assert_eq!(token("7").unwrap().as_deref(), Some("7"));
        assert_eq!(token("7").unwrap(), token("7").unwrap());
        assert_ne!(token("7").unwrap(), token("9").unwrap());
    }
    // Levels C and C+: the publication that last wrote the table.
    for level in [TableLevel::C, TableLevel::CPlus] {
        let written = data_token(level, TableData::Written, &first).unwrap();
        assert_eq!(written.as_deref(), Some(first.as_str()));
        let kept = data_token(level, TableData::Kept(first.as_str()), &second).unwrap();
        assert_eq!(kept, written, "a table not written keeps its token");
        let rewritten = data_token(level, TableData::Written, &second).unwrap();
        assert_ne!(rewritten, written, "a table written again gets a new token");
    }
    // Level F: no token, so the member is absent, and the entry is live.
    assert_eq!(data_token(TableLevel::F, TableData::Live, &first), Ok(None));
    let mut live = table();
    live.level = TableLevel::F;
    live.live = true;
    live.data_token = data_token(TableLevel::F, TableData::Live, &first).unwrap();
    let entry = serde_json::to_value(&live).unwrap();
    assert!(entry.get("data_token").is_none(), "{entry}");
    assert_eq!(entry["live"], Value::Bool(true));

    for (level, data) in [
        (TableLevel::A, TableData::Written),
        (TableLevel::C, TableData::ChangedAt("7")),
        (TableLevel::F, TableData::Kept("x")),
        (TableLevel::B, TableData::Live),
    ] {
        assert!(matches!(
            data_token(level, data, &first),
            Err(TokenError::Mismatch { .. })
        ));
    }
}

#[test]
fn mg_req_0255_readable_until_is_kept() {
    assert_eq!(DEFAULT_ROLLBACK_WINDOW, Duration::from_secs(7 * 24 * 3_600));
    let published = noon(123_456_789);
    assert_eq!(rfc3339(published), "2026-11-29T12:00:00.123Z");
    let until = readable_until(published, DEFAULT_ROLLBACK_WINDOW);
    assert_eq!(rfc3339(until), "2026-12-06T12:00:00.123Z");
    assert_eq!(
        rfc3339(readable_until(published, Duration::from_secs(3_600))),
        "2026-11-29T13:00:00.123Z"
    );

    // A manifest published with the default window keeps its `readable_until` after the
    // window of the environment becomes shorter.
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let id = manifest_id('1');
    let mut body = manifest(&id, None);
    body.published_at = rfc3339(published);
    body.readable_until = rfc3339(until);
    let first = seal(body, None).unwrap();
    store.write_manifest(&id, first.bytes()).unwrap();

    let shorter = Duration::from_secs(86_400);
    let next_id = manifest_id('2');
    let mut next = manifest(&next_id, Some(&id));
    next.published_at = rfc3339(noon(HOUR));
    next.readable_until = rfc3339(readable_until(noon(HOUR), shorter));
    let next = seal(next, Some(first.hash())).unwrap();
    store.write_manifest(&next_id, next.bytes()).unwrap();

    let stored: Value = serde_json::from_slice(&store.read_manifest(&id).unwrap()).unwrap();
    assert_eq!(stored["readable_until"], "2026-12-06T12:00:00.123Z");
    assert_eq!(store.read_manifest(&id).unwrap(), first.bytes());
    let stored: Value = serde_json::from_slice(&store.read_manifest(&next_id).unwrap()).unwrap();
    assert_eq!(stored["readable_until"], "2026-11-30T13:00:00.000Z");
}

/// MG-REQ-0384 and MG-REQ-0259.2: a target written as an interval is `<n>m|h|d` in the entry,
/// and judges the age as its short form does.
#[test]
fn mg_req_0384_fresh_in_the_manifest_keeps_its_form() {
    let extracted = noon(-36 * HOUR);
    for (declared, written) in [
        ("1 day 12 hours", "36h"),
        ("6 hours", "6h"),
        ("90 minutes", "90m"),
        ("2 days", "2d"),
    ] {
        let judged = freshness(Some(extracted), Some(declared), noon(0)).unwrap();
        assert_eq!(judged.freshness.fresh.as_deref(), Some(written));
    }
    // MG-REQ-1546.1: the short form is that of the manifest alone, never of a project file.
    for other in ["6 seconds", "36h"] {
        let refused = freshness(Some(extracted), Some(other), noon(0));
        assert_eq!(refused, Err(FreshnessError::Duration(other.to_owned())));
    }
}

#[test]
fn mg_req_0259_freshness_in_manifest() {
    let extracted = noon(-6 * HOUR + 999_999);
    let fresh = freshness(Some(extracted), Some("6 hours"), noon(0)).unwrap();
    assert_eq!(
        fresh.freshness.data_as_of.as_deref(),
        Some("2026-11-29T06:00:00.000Z"),
        "truncated to the millisecond"
    );
    assert_eq!(fresh.freshness.fresh.as_deref(), Some("6h"));
    assert!(!fresh.stale, "an age equal to `fresh` is not stale");

    let stale = freshness(Some(extracted), Some("6 hours"), noon(SECOND / 1_000)).unwrap();
    assert!(stale.stale, "an age above `fresh` is stale");
    for (target, is_stale) in [
        ("359 minutes", true),
        ("361 minutes", false),
        ("1 day", false),
    ] {
        let at = freshness(Some(extracted), Some(target), noon(0)).unwrap();
        assert_eq!(at.stale, is_stale, "{target}");
    }

    // A `connect` or `live` table has no `data_as_of`, and a model may declare no `fresh`:
    // the members are absent, never null, and the table is never stale for its age.
    let mut entry = table();
    let none = freshness(None, Some("1 hour"), noon(0)).unwrap();
    assert!(!none.stale);
    entry.freshness = freshness(None, None, noon(0)).unwrap().freshness;
    let value = serde_json::to_value(&entry).unwrap();
    assert_eq!(value["freshness"], serde_json::json!({}));
    let undeclared = freshness(Some(extracted), None, noon(100 * HOUR)).unwrap();
    assert!(!undeclared.stale);

    // The entry of a stale table carries `health.status` `stale`, and validates.
    let mut stale_entry = table();
    stale_entry.freshness = stale.freshness;
    stale_entry.health.status = if stale.stale {
        HealthStatus::Stale
    } else {
        HealthStatus::Healthy
    };
    let mut body = manifest(&manifest_id('1'), None);
    body.tables = vec![stale_entry];
    let sealed: Value = serde_json::from_slice(seal(body, None).unwrap().bytes()).unwrap();
    assert_eq!(sealed["tables"][0]["health"]["status"], "stale");
}

#[test]
fn mg_req_0259_a_wrong_duration_is_refused() {
    let extracted = noon(-6 * HOUR);
    for wrong in [
        "6",
        "hours",
        "0 hours",
        "-1 hour",
        "6 weeks",
        "1.5 hours",
        "",
    ] {
        assert_eq!(
            freshness(Some(extracted), Some(wrong), noon(0)),
            Err(FreshnessError::Duration(wrong.to_owned())),
            "{wrong}"
        );
    }
}

#[test]
fn mg_req_1121_freshness_of_an_entry_judged_later() {
    let member = |data_as_of: Option<&str>, fresh: Option<&str>| Freshness {
        data_as_of: data_as_of.map(str::to_owned),
        fresh: fresh.map(str::to_owned),
    };
    let six = Some("2026-11-29T06:00:00.000Z");
    assert!(
        !stale_at(&member(six, Some("6h")), noon(0)),
        "equal is not older"
    );
    assert!(stale_at(&member(six, Some("6h")), noon(SECOND / 1_000)));
    assert!(stale_at(&member(six, Some("359m")), noon(0)));
    for unjudged in [
        member(None, Some("1h")),
        member(six, None),
        member(six, Some("6x")),
        member(Some("yesterday"), Some("1h")),
    ] {
        assert!(!stale_at(&unjudged, noon(100 * HOUR)), "{unjudged:?}");
    }
}

#[test]
fn mg_req_0253_times_are_read_back_as_written() {
    for nanos in [0, -1_000_000, 123_000_000, 86_400 * SECOND * 90] {
        let time = noon(nanos);
        assert_eq!(parse_rfc3339(&rfc3339(time)), Some(time));
    }
    assert_eq!(parse_rfc3339("2026-11-29T12:00:00Z"), Some(noon(0)));
    assert_eq!(
        parse_rfc3339("2026-11-29T12:00:00.5Z"),
        Some(noon(SECOND / 2))
    );
    assert_eq!(
        parse_rfc3339("2024-02-29T00:00:00Z")
            .map(rfc3339)
            .as_deref(),
        Some("2024-02-29T00:00:00.000Z")
    );
    let wrong = [
        "2026-11-29 12:00:00Z",
        "2026-11-29T12:00:00",
        "2026-13-01T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "2026-11-29T24:00:00Z",
        "2026-11-29T12:00:00.1234567890Z",
        "2026-1-29T12:00:00Z",
        "2026-11-29T12:00:00.Z1",
    ];
    for text in wrong {
        assert_eq!(parse_rfc3339(text), None, "{text}");
    }
}
