//! MG-REQ-0157: what a project file says is what Mergus reads from it, and the values Mergus
//! writes in a project file read back equal.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::time::Duration;

use jiff::civil::{DateTime, date};
use mergus_ports::{quote_identifier, quote_literal};
use mergus_project::{
    Cron, IdKind, Identifier, PartitionBy, Renames, canonical_sql, parse_positive, parse_wall_time,
    read_sql_steps, toml_to_json,
};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

/// A value as TOML writes it inline, and as JSON.
type Written = (String, Value);

/// `text` as a TOML basic string.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' | '\\' => {
                out.push('\\');
                out.push(character);
            }
            control if control.is_control() => {
                let _ = write!(out, "\\U{:08X}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Any text but one with an expression, which Mergus refuses (MG-REQ-0364).
fn texts() -> impl Strategy<Value = String> {
    any::<String>().prop_map(|text| text.replace('{', "("))
}

fn leaves() -> impl Strategy<Value = Written> {
    prop_oneof![
        texts().prop_map(|text| (quoted(&text), Value::from(text))),
        any::<i64>().prop_map(|number| (number.to_string(), Value::from(number))),
        (any::<u32>()).prop_map(|number| (format!("0x{number:x}"), Value::from(number))),
        proptest::num::f64::NORMAL.prop_map(|number| (format!("{number:?}"), Value::from(number))),
        any::<bool>().prop_map(|flag| (flag.to_string(), Value::from(flag))),
        "[12][0-9]{3}-(0[1-9]|1[0-2])-(0[1-9]|1[0-9]|2[0-8])(T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\\.[0-9]{0,8}[1-9])?(Z|[+-](0[1-9]|1[0-9]):[0-5][0-9])?)?"
            .prop_map(|time| (time.clone(), Value::from(time))),
    ]
}

/// Tables of up to four keys.
fn tables(
    value: impl Strategy<Value = Written>,
) -> impl Strategy<Value = BTreeMap<String, Written>> {
    proptest::collection::btree_map(texts(), value, 0..4)
}

fn values() -> impl Strategy<Value = Written> {
    leaves().prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(|items| {
                let (texts, values): (Vec<_>, Vec<_>) = items.into_iter().unzip();
                (format!("[{}]", texts.join(", ")), Value::Array(values))
            }),
            tables(inner).prop_map(|table| {
                let entries: Vec<String> = table
                    .iter()
                    .map(|(key, (text, _))| format!("{} = {text}", quoted(key)))
                    .collect();
                (format!("{{ {} }}", entries.join(", ")), object(table))
            }),
        ]
    })
}

fn object(table: BTreeMap<String, Written>) -> Value {
    let entries = table.into_iter().map(|(key, (_, value))| (key, value));
    Value::Object(Map::from_iter(entries))
}

/// The lines of the keys of `table`.
fn lines(table: &BTreeMap<String, Written>) -> String {
    table
        .iter()
        .fold(String::new(), |mut out, (key, (text, _))| {
            let _ = writeln!(out, "{} = {text}", quoted(key));
            out
        })
}

fn identifiers(kind: IdKind) -> impl Strategy<Value = String> {
    "[a-z2-7]{16}".prop_map(move |body| format!("{}_{body}", kind.prefix()))
}

/// The entries of one table of `ids.toml`: distinct identifiers by name.
fn renames(kind: IdKind) -> impl Strategy<Value = BTreeMap<String, String>> {
    proptest::collection::btree_set(identifiers(kind), 0..5).prop_flat_map(|ids| {
        proptest::collection::btree_set(any::<String>(), ids.len())
            .prop_map(move |names| names.into_iter().zip(ids.clone()).collect())
    })
}

/// A set of values of a cron field, and one way to write it as a list of ranges.
fn cron_field(low: i8, high: i8) -> impl Strategy<Value = (String, BTreeSet<i8>)> {
    let item = (low..=high, low..=high, 1_i8..=7).prop_map(|(one, other, step)| {
        let (first, last) = (one.min(other), one.max(other));
        let values: Vec<i8> = (first..=last).step_by(step.unsigned_abs().into()).collect();
        let text = match (first == last, step) {
            (true, _) => first.to_string(),
            (false, 1) => format!("{first}-{last}"),
            (false, _) => format!("{first}-{last}/{step}"),
        };
        (text, values)
    });
    proptest::collection::vec(item, 1..4).prop_map(|items| {
        let texts: Vec<&str> = items.iter().map(|(text, _)| text.as_str()).collect();
        let values = items
            .iter()
            .flat_map(|(_, values)| values.clone())
            .collect();
        (texts.join(","), values)
    })
}

/// The values of `candidates` at which the cron `text` matches the time `at` gives.
fn matching(
    text: &str,
    candidates: std::ops::RangeInclusive<i8>,
    at: impl Fn(i8) -> DateTime,
) -> BTreeSet<i8> {
    let cron = Cron::parse(text).unwrap();
    candidates
        .filter(|value| cron.matches(at(*value)))
        .collect()
}

/// A piece of the text of a step.
fn sql_pieces() -> impl Strategy<Value = String> {
    prop_oneof![
        proptest::sample::select(vec![
            "a",
            "1.5",
            ",",
            "+",
            "FROM t",
            "\n",
            "\n\n",
            "\r\n",
            "  ",
            "\t",
            "(b)",
            "( (\n) )",
            "''",
            "$$ ) $$",
            "$x$ ' $x$",
            "E'\\''",
            "/* ) /* ' */ */",
            "-- ) '\n",
            "--\n",
            ";",
        ])
        .prop_map(|piece| if piece == ";" {
            String::new()
        } else {
            piece.to_owned()
        }),
        any::<String>().prop_map(|text| quote_literal(&text).into()),
        "[a-z \n\"]{1,8}".prop_map(|name| quote_identifier(&name).into()),
    ]
}

fn queries() -> impl Strategy<Value = String> {
    (proptest::collection::vec(sql_pieces(), 0..8), "[ \n]{0,3}")
        .prop_map(|(pieces, indent)| format!("{indent}SELECT {}", pieces.join(" ")))
}

/// Comments before a step.
fn comments() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "( {0,2}--[a-z' ]{0,8}\n){1,3}",
        "/\\*[a-z' \n]{0,12}\\*/ ?",
    ]
}

/// The text of a `.sql` model and the names its steps have.
fn models() -> impl Strategy<Value = (String, Vec<String>)> {
    let name = prop_oneof!["[a-z_][a-z0-9_]{0,8}", "[^\u{0}]{1,8}"];
    let columns = proptest::option::of(proptest::collection::vec("[a-z]{1,4}", 1..3));
    let materialized = proptest::sample::select(vec!["", "MATERIALIZED ", "not materialized "]);
    let step = (comments(), name, columns, materialized, queries());
    let steps = proptest::collection::vec(step, 0..4);
    (steps, comments(), queries()).prop_map(|(steps, comment, last)| {
        let mut names: Vec<String> = steps.iter().map(|step| step.1.clone()).collect();
        names.push(format!("_step{}", steps.len() + 1));
        let steps: Vec<String> = steps
            .into_iter()
            .map(|(comment, name, columns, materialized, query)| {
                let name = quote_identifier(&name);
                let columns = columns.map_or(String::new(), |all| format!("({})", all.join(", ")));
                format!("{comment}{name}{columns} AS {materialized}({query})")
            })
            .collect();
        let with = if steps.is_empty() { "" } else { "WITH " };
        (
            format!("{with}{}\n{comment}{last}", steps.join(",\n")),
            names,
        )
    })
}

proptest! {
    #[test]
    fn mg_req_0157_project_toml_round_trips(
        root in tables(values()),
        sections in proptest::collection::btree_map(texts(), tables(values()), 0..3),
    ) {
        let mut text = lines(&root);
        let mut expected = object(root);
        for (name, table) in sections {
            let entries = expected.as_object_mut().unwrap();
            if entries.contains_key(&name) {
                continue;
            }
            let _ = write!(text, "[{}]\n{}", quoted(&name), lines(&table));
            entries.insert(name, object(table));
        }
        prop_assert_eq!(toml_to_json("project.toml", &text), Ok(expected), "{}", text);
    }

    #[test]
    fn mg_req_0157_identifiers_round_trip(
        text in proptest::sample::select(vec![
            IdKind::Model, IdKind::Source, IdKind::SourceTable, IdKind::Column,
        ]).prop_flat_map(|kind| (Just(kind), identifiers(kind))),
    ) {
        let (kind, text) = text;
        let identifier = Identifier::parse(&text).unwrap();
        prop_assert_eq!(identifier.kind(), kind);
        prop_assert_eq!(identifier.to_string(), text);
    }

    #[test]
    fn mg_req_0157_ids_toml_round_trips(
        models in renames(IdKind::Model),
        sources in renames(IdKind::Source),
    ) {
        let mut text = String::new();
        for (table, entries) in [("model", &models), ("source", &sources)] {
            let _ = writeln!(text, "[{table}]");
            for (name, id) in entries {
                let _ = writeln!(text, "{} = \"{id}\"", quoted(name));
            }
        }
        let read = Renames::parse("ids.toml", &text).unwrap();
        for (name, id) in &models {
            let found = read.model(name).map(ToString::to_string);
            prop_assert_eq!(found.as_ref(), Some(id));
        }
        for (name, id) in &sources {
            let found = read.source(name).map(ToString::to_string);
            prop_assert_eq!(found.as_ref(), Some(id));
        }
    }

    #[test]
    fn mg_req_0157_limits_round_trip(
        number in 1_u64..,
        (count, unit) in (1_u64..=999_999_999_999_999, 0_usize..3),
    ) {
        prop_assert_eq!(parse_positive(&number.to_string()), Some(number));
        let (letter, seconds) = [("s", 1), ("m", 60), ("h", 3_600)][unit];
        prop_assert_eq!(
            parse_wall_time(&format!("{count}{letter}")),
            Some(Duration::from_secs(count * seconds))
        );
    }

    #[test]
    fn mg_req_0157_partitions_round_trip(
        column in "[a-z][a-z0-9_]{0,20}",
        grain in proptest::sample::select(vec!["day", "week", "month", "quarter", "year"]),
    ) {
        let by = PartitionBy { column, grain: grain.to_owned() };
        prop_assert_eq!(PartitionBy::parse(&by.to_string()), Some(by.clone()));
        let deprecated = format!("{}:{}", by.column, by.grain);
        prop_assert_eq!(PartitionBy::parse(&deprecated), Some(by));
    }

    /// The values each field of a cron matches are the values it was written from.
    #[test]
    fn mg_req_0157_crons_round_trip(
        (minute, minutes) in cron_field(0, 59),
        (hour, hours) in cron_field(0, 23),
        (day, days) in cron_field(1, 31),
        (month, months) in cron_field(1, 12),
        (weekday, weekdays) in cron_field(0, 6),
    ) {
        let whole = Cron::parse(&format!("{minute} {hour} {day} {month} {weekday}"));
        prop_assert!(whole.is_ok());
        // 2026-03-01 is a Sunday.
        let at = |month, day, hour, minute| date(2026, month, day).at(hour, minute, 0, 0);
        let first = |values: &BTreeSet<i8>| *values.first().unwrap();
        let (h, mo) = (first(&hours), first(&months));
        let text = format!("{minute} {hour} * {month} *");
        prop_assert_eq!(matching(&text, 0..=59, |m| at(mo, 1, h, m)), minutes.clone());
        prop_assert_eq!(matching(&text, 0..=23, |h| at(mo, 1, h, first(&minutes))), hours);
        prop_assert_eq!(matching(&text, 1..=12, |mo| at(mo, 1, h, first(&minutes))), months);
        let text = format!("* * {day} * *");
        prop_assert_eq!(matching(&text, 1..=31, |d| at(3, d, 0, 0)), days.clone());
        let text = format!("* * * * {weekday}");
        prop_assert_eq!(matching(&text, 0..=6, |d| at(3, d + 1, 0, 0)), weekdays.clone());
        let text = format!("* * {day} * {weekday}");
        let either = (1..=31).filter(|d| days.contains(d) || weekdays.contains(&((d - 1) % 7)));
        prop_assert_eq!(matching(&text, 1..=31, |d| at(3, d, 0, 0)), either.collect());
    }

    /// The canonical text of the steps read from a model reads back as those steps, and is
    /// its own canonical text.
    #[test]
    fn mg_req_0157_sql_steps_round_trip((text, names) in models()) {
        let steps = read_sql_steps("models/m.sql", &text).unwrap();
        let read: Vec<&str> = steps.iter().map(|step| step.name.as_str()).collect();
        prop_assert_eq!(read, names);
        let canonical = canonical_sql("models/m.sql", &steps).unwrap();
        let again = read_sql_steps("models/m.sql", &canonical).unwrap();
        prop_assert_eq!(&again, &steps);
        prop_assert_eq!(canonical_sql("models/m.sql", &again).unwrap(), canonical);
    }
}

/// The date forms the generator above writes are those of MG-REQ-0365.
#[test]
fn mg_req_0157_dates_are_read_as_text() {
    let read = toml_to_json("project.toml", "at = 2026-01-02T03:04:05.06-05:00").unwrap();
    assert_eq!(read, json!({ "at": "2026-01-02T03:04:05.06-05:00" }));
}
