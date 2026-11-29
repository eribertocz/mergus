//! Validation of a JSON value against a [`Schema`], following JSON Schema 2020-12 for the
//! supported keywords, and [`validate_manifest`], which also checks the formats of a manifest
//! that the schema types as strings (MG-REQ-0253.8).

use std::fmt;

use serde_json::Value;

use crate::Contract;
use crate::emit::{EmitError, ValidDocument};
use crate::generated::mergus_manifest_v1::MergusManifest;
use crate::schema::{Kind, Node, Schema};

/// One way a document breaks its schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The JSON pointer of the offending value, empty for the document itself.
    pub pointer: String,
    /// What is wrong with it.
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.pointer, self.message)
    }
}

impl Schema {
    /// Returns every violation of `value` against this schema, in document order; none when
    /// it is valid.
    pub fn validate(&self, value: &Value) -> Vec<Violation> {
        let mut violations = Vec::new();
        self.check(&self.root, value, "", &mut violations);
        violations
    }

    fn check(&self, node: &Node, value: &Value, pointer: &str, out: &mut Vec<Violation>) {
        let mut report = |message: String| {
            out.push(Violation {
                pointer: pointer.to_owned(),
                message,
            });
        };
        if let Some(kind) = node.kind
            && !has_kind(value, kind)
        {
            report(format!("the value is not of type `{}`", kind_name(kind)));
        }
        if let Some(constant) = &node.constant
            && !same(value, constant)
        {
            report(format!("the value is not the constant {constant}"));
        }
        if let Some(choices) = &node.choices
            && !choices.iter().any(|choice| same(value, choice))
        {
            report("the value is not one of the values of `enum`".to_owned());
        }
        if let Some(name) = &node.reference
            && let Some(def) = self.defs.get(name)
        {
            self.check(def, value, pointer, out);
        }
        if let Value::Object(members) = value {
            self.check_object(node, members, pointer, out);
        }
        if let (Value::Array(items), Some(schema)) = (value, &node.items) {
            for (index, item) in items.iter().enumerate() {
                self.check(schema, item, &format!("{pointer}/{index}"), out);
            }
        }
    }

    fn check_object(
        &self,
        node: &Node,
        members: &serde_json::Map<String, Value>,
        pointer: &str,
        out: &mut Vec<Violation>,
    ) {
        for name in &node.required {
            if !members.contains_key(name) {
                out.push(Violation {
                    pointer: pointer.to_owned(),
                    message: format!("the required property `{name}` is missing"),
                });
            }
        }
        for (name, member) in members {
            let at = format!("{pointer}/{}", escape(name));
            match node.properties.get(name) {
                Some(schema) => self.check(schema, member, &at, out),
                None if node.closed => out.push(Violation {
                    pointer: at,
                    message: "the property is not allowed".to_owned(),
                }),
                None => {}
            }
        }
    }
}

/// Escapes one reference token of a JSON pointer (RFC 6901).
fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn has_kind(value: &Value, kind: Kind) -> bool {
    match kind {
        Kind::Null => value.is_null(),
        Kind::Boolean => value.is_boolean(),
        Kind::Object => value.is_object(),
        Kind::Array => value.is_array(),
        Kind::Number => value.is_number(),
        Kind::Integer => is_integer(value),
        Kind::String => value.is_string(),
    }
}

/// An integer is a number with no fractional part, such as `1` or `1.0`.
fn is_integer(value: &Value) -> bool {
    match value {
        Value::Number(number) => {
            number.is_i64() || number.is_u64() || number.as_f64().is_some_and(|n| n.fract() == 0.0)
        }
        _ => false,
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Null => "null",
        Kind::Boolean => "boolean",
        Kind::Object => "object",
        Kind::Array => "array",
        Kind::Number => "number",
        Kind::Integer => "integer",
        Kind::String => "string",
    }
}

/// JSON equality: numbers are equal when their values are, whatever their notation.
fn same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => match (left.as_i64(), right.as_i64()) {
            (Some(left), Some(right)) => left == right,
            _ => match (left.as_u64(), right.as_u64()) {
                (Some(left), Some(right)) => left == right,
                _ => left.as_f64() == right.as_f64(),
            },
        },
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(l, r)| same(l, r))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, l)| right.get(key).is_some_and(|r| same(l, r)))
        }
        _ => left == right,
    }
}

/// The members of a `pin` of each `kind` besides `kind`, and whether each is required
/// (MG-REQ-0253.2).
const PIN_MEMBERS: [(&str, &[(&str, bool)]); 7] = [
    ("ducklake_snapshot", &[("snapshot_id", true)]),
    ("iceberg_snapshot", &[("snapshot_id", true)]),
    ("delta_version", &[("version", true)]),
    ("parquet_files", &[("files", true)]),
    ("connect", &[("version", false)]),
    ("clickhouse_table", &[("table", true)]),
    ("live", &[]),
];

/// The levels whose `data_token` is a version (MG-REQ-0253.8).
const VERSIONED_LEVELS: [&str; 3] = ["A", "A-ext", "B"];

/// The formats of the members of a manifest (MG-REQ-0253.8).
#[derive(Clone, Copy)]
enum Format {
    Id,
    Time,
    Hash,
    Version,
    Duration,
    NonEmpty,
    Count,
}

/// Validates `manifest` against the `mergus_manifest` schema, then checks the format of
/// every member and that each `pin` has exactly the members of its `kind` (MG-REQ-0253.8).
///
/// # Errors
///
/// Fails as [`crate::validate`] does, and with [`EmitError::Invalid`] listing every member
/// whose format is wrong and every `pin` whose members do not match its `kind`.
pub fn validate_manifest(manifest: &MergusManifest) -> Result<ValidDocument, EmitError> {
    let valid = crate::emit::validate(manifest)?;
    let mut out = Vec::new();
    let value = valid.value();
    for (member, format) in [
        ("manifest_id", Format::Id),
        ("previous_manifest_id", Format::Id),
        ("run_id", Format::Id),
        ("published_at", Format::Time),
        ("readable_until", Format::Time),
        ("previous_hash", Format::Hash),
        ("hash", Format::Hash),
    ] {
        check_format(value, "", member, format, &mut out);
    }
    for document in ["schema_document_id", "state_document_id"] {
        let at = format!("/{document}");
        check_format(&value[document], &at, "origin", Format::NonEmpty, &mut out);
        check_format(&value[document], &at, "snapshot", Format::Version, &mut out);
    }
    for (index, catalog) in entries(value, "catalogs") {
        let at = format!("/catalogs/{index}");
        check_format(catalog, &at, "snapshot_id", Format::Version, &mut out);
    }
    for (index, table) in entries(value, "tables") {
        check_table(table, &format!("/tables/{index}"), &mut out);
    }
    if out.is_empty() {
        Ok(valid)
    } else {
        Err(EmitError::Invalid {
            contract: MergusManifest::NAME,
            violations: out,
        })
    }
}

fn entries<'a>(value: &'a Value, member: &str) -> impl Iterator<Item = (usize, &'a Value)> {
    value
        .get(member)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
}

/// Checks the formats of one table entry and the members of its `pin`.
fn check_table(table: &Value, at: &str, out: &mut Vec<Violation>) {
    check_format(table, at, "data_version", Format::Version, out);
    if VERSIONED_LEVELS.contains(&table["level"].as_str().unwrap_or_default()) {
        check_format(table, at, "data_token", Format::Version, out);
    }
    check_format(table, at, "row_count", Format::Count, out);
    let freshness = format!("{at}/freshness");
    check_format(
        &table["freshness"],
        &freshness,
        "data_as_of",
        Format::Time,
        out,
    );
    check_format(
        &table["freshness"],
        &freshness,
        "fresh",
        Format::Duration,
        out,
    );
    let quality = format!("{at}/quality");
    for count in ["passed", "warned", "failed"] {
        check_format(&table["quality"], &quality, count, Format::Count, out);
    }
    let pin = &table["pin"];
    let at = format!("{at}/pin");
    check_format(pin, &at, "snapshot_id", Format::Version, out);
    check_format(pin, &at, "version", Format::Version, out);
    let kind = pin["kind"].as_str().unwrap_or_default();
    let Some((_, members)) = PIN_MEMBERS.iter().find(|(name, _)| *name == kind) else {
        return;
    };
    for (name, required) in *members {
        if *required && pin.get(*name).is_none() {
            out.push(violation(&at, format!("a `{kind}` pin needs `{name}`")));
        }
    }
    let members_of_pin = pin.as_object().into_iter().flat_map(|object| object.keys());
    for name in members_of_pin {
        if name != "kind" && !members.iter().any(|(member, _)| member == name) {
            out.push(violation(
                &format!("{at}/{name}"),
                format!("a `{kind}` pin has no `{name}`"),
            ));
        }
    }
}

/// Checks the format of `object[member]`, when it is present.
fn check_format(object: &Value, at: &str, member: &str, format: Format, out: &mut Vec<Violation>) {
    let Some(value) = object.get(member) else {
        return;
    };
    let text = value.as_str().unwrap_or_default();
    let (valid, expected) = match format {
        Format::Id => (
            is_id(text),
            "32 lowercase hexadecimal characters, not all zero",
        ),
        Format::Time => (
            is_time(text),
            "an RFC 3339 UTC time with milliseconds and `Z`",
        ),
        Format::Hash => (
            text.strip_prefix("sha256:")
                .is_some_and(|hex| hex.len() == 64 && is_lower_hex(hex)),
            "`sha256:` and 64 lowercase hexadecimal digits",
        ),
        Format::Version => (is_digits(text), "a string of decimal digits"),
        Format::Duration => (
            is_duration(text),
            "a positive integer followed by `m`, `h` or `d`",
        ),
        Format::NonEmpty => (!text.is_empty(), "a non-empty string"),
        Format::Count => (
            value.as_i64().is_some_and(|count| count >= 0) || value.is_u64(),
            "an integer from 0",
        ),
    };
    if !valid {
        out.push(violation(
            &format!("{at}/{member}"),
            format!("the value is not {expected}"),
        ));
    }
}

fn violation(pointer: &str, message: String) -> Violation {
    Violation {
        pointer: pointer.to_owned(),
        message,
    }
}

fn is_lower_hex(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_id(text: &str) -> bool {
    text.len() == 32 && is_lower_hex(text) && text.bytes().any(|byte| byte != b'0')
}

fn is_duration(text: &str) -> bool {
    let Some(count) = text.strip_suffix(['m', 'h', 'd']) else {
        return false;
    };
    is_digits(count) && count.bytes().any(|byte| byte != b'0')
}

/// Whether `text` is `YYYY-MM-DDTHH:MM:SS.mmmZ` with a valid month, day, hour, minute and
/// second.
fn is_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    let shape = b"0000-00-00T00:00:00.000Z";
    if bytes.len() != shape.len() {
        return false;
    }
    let matches = bytes
        .iter()
        .zip(shape)
        .all(|(byte, expected)| match expected {
            b'0' => byte.is_ascii_digit(),
            other => byte == other,
        });
    let number = |range: std::ops::Range<usize>| {
        text.get(range)
            .and_then(|part| part.parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    };
    matches
        && (1..=12).contains(&number(5..7))
        && (1..=31).contains(&number(8..10))
        && number(11..13) < 24
        && number(14..16) < 60
        && number(17..19) < 61
}
