//! MG-REQ-0157: the values of a project file and of the ops tables that have a written form
//! of their own read back equal.

#![cfg(test)]

use mergus_adapter_ducklake::Profile;
use mergus_catalog::parse_rfc3339;
use mergus_ops::{LineKind, rfc3339};
use mergus_security::{Reference, SecretRef};
use mergus_source::{Dialect, Load, Mode, SourceKind, Temporal, Window};
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Value, json};

use crate::properties::times;

/// The microseconds of a day.
const DAY: i64 = 86_400_000_000;

/// A name of one of the closed lists, or any other word.
fn words() -> impl Strategy<Value = String> {
    let known = select(vec![
        "local",
        "shared",
        "cloud",
        "low",
        "normal",
        "high",
        "database",
        "files",
        "rest",
        "copy",
        "connect",
        "live",
        "event",
        "step",
        "quality",
        "profile",
        "failing_row",
        "load",
        "lineage",
        "incident",
    ]);
    prop_oneof![known.prop_map(str::to_owned), "[a-z_]{0,8}"]
}

/// Whether `read` gives a value exactly when `word` is one of `names`.
fn reads(word: &str, names: &[&str], read: bool) -> bool {
    names.contains(&word) == read
}

proptest! {
    #[test]
    fn mg_req_0157_names_round_trip(word in words()) {
        let word = word.as_str();
        let shown = LineKind::parse(word).map(|kind| kind.name().to_owned());
        prop_assert_eq!(shown.as_deref().unwrap_or(word), word);
        prop_assert!(reads(
            word,
            &["event", "step", "quality", "profile", "failing_row", "load", "lineage", "incident"],
            shown.is_some(),
        ));
        let shown = SourceKind::parse(word).map(|kind| kind.to_string());
        prop_assert_eq!(shown.as_deref().unwrap_or(word), word);
        prop_assert!(reads(word, &["database", "files", "rest"], shown.is_some()));
        let shown = Mode::parse(word).map(|mode| mode.to_string());
        prop_assert_eq!(shown.as_deref().unwrap_or(word), word);
        prop_assert!(reads(word, &["copy", "connect", "live"], shown.is_some()));
        let shown = Profile::parse(word).map(|profile| format!("{profile:?}").to_lowercase());
        prop_assert_eq!(shown.as_deref().unwrap_or(word), word);
        prop_assert!(reads(word, &["local", "shared", "cloud"], shown.is_some()));
        let shown = Load::parse(word).map(|load| format!("{load:?}").to_lowercase());
        prop_assert_eq!(shown.as_deref().unwrap_or(word), word);
        prop_assert!(reads(word, &["low", "normal", "high"], shown.is_some()));
    }

    #[test]
    fn mg_req_0157_secret_references_round_trip(
        name in "[a-z][a-z0-9_]{0,20}",
        path in ".+",
    ) {
        let secret = SecretRef::from_name(&name).unwrap();
        prop_assert_eq!(SecretRef::parse(&secret.to_string()), Some(secret.clone()));
        let reference = Reference::Name(secret);
        prop_assert_eq!(Reference::parse(&reference.to_string()), Some(reference));
        prop_assert_eq!(Reference::parse(&format!("secret:{name}")), None);
        let file = Reference::File(path);
        prop_assert_eq!(Reference::parse(&file.to_string()), Some(file.clone()));
        prop_assert_eq!(SecretRef::parse(&file.to_string()), None);
    }

    #[test]
    fn mg_req_0157_windows_round_trip(start in 0..1_440, end in 0..1_440) {
        let text = |minute: i32| format!("{:02}:{:02}", minute / 60, minute % 60);
        let (start, end) = (text(start), text(end));
        let table = json!({ "start": format!("{start}:00"), "end": format!("{end}:00") });
        let read = Window::parse(&table).unwrap();
        prop_assert_eq!(read.to_string(), format!("{start}-{end}"));
    }

    #[test]
    fn mg_req_0157_incremental_values_round_trip(
        // From 0001-01-01 to 9999-12-31, the years of four digits.
        days in -719_162_i64..=2_932_896,
        micros in 0..DAY,
    ) {
        let at = days * DAY + micros;
        prop_assert_eq!(Temporal::Date.parse(&Temporal::Date.format(at)), Some(days * DAY));
        for kind in [Temporal::Timestamp, Temporal::TimestampTz] {
            prop_assert_eq!(kind.parse(&kind.format(at)), Some(at));
        }
    }

    #[test]
    fn mg_req_0157_dialects_round_trip(
        texts in proptest::array::uniform4(any::<String>()),
        header in any::<bool>(),
    ) {
        let [delimiter, quote, escape, encoding] = texts;
        let dialect = Dialect { delimiter, quote, escape, header, encoding };
        let read: Value = serde_json::from_str(&dialect.to_json()).unwrap();
        prop_assert_eq!(read, json!({
            "delimiter": dialect.delimiter,
            "quote": dialect.quote,
            "escape": dialect.escape,
            "header": dialect.header,
            "encoding": dialect.encoding,
        }));
    }

    #[test]
    fn mg_req_0157_ops_times_round_trip(time in times()) {
        prop_assert_eq!(parse_rfc3339(&rfc3339(time)), Some(time));
    }
}
