//! Validation of a JSON value against a [`Schema`], following JSON Schema 2020-12 for the
//! supported keywords, and [`validate_manifest`], which also checks the formats of a manifest
//! that the schema types as strings (MG-REQ-0253.8).
// size: issue #350 lets the manifest format checks of MG-REQ-0253.8 live only in this file
// of `mergus-contracts`, next to the schema validator; a later issue may move them out.

use serde_json::Value;

use crate::emit::{EmitError, ValidDocument};
use crate::generated::mergus_manifest_v1::MergusManifest;
use crate::generated::mergus_manifest_v2::MergusManifest as WithoutMetrics;
use crate::schema::{Kind, Node, Schema, SchemaError};
use crate::time::is_rfc3339_millis;
use crate::{Contract, Text, Told, text};

/// One way a document breaks its schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The JSON pointer of the offending value, empty for the document itself.
    pub pointer: String,
    /// What is wrong with it.
    pub message: Text,
}

impl Told for Violation {
    fn text(&self) -> Text {
        text!(
            "contracts-violation",
            pointer = &self.pointer,
            message = &self.message
        )
    }
}

displayed!(Violation);

/// Every one of `violations`, one after another, as a message shows them.
pub(crate) fn listed(violations: &[Violation]) -> text::Value {
    let texts = violations.iter().map(Told::text).collect();
    text::Value::Listed(texts, "; ")
}

/// Checks `document` against the JSON Schema `schema`, the text of a file of `schemas/`, and
/// returns every violation, none when it is valid. Every document of a contract is checked
/// here, whether it is emitted, read or the pointer of an environment (MG-REQ-0155).
///
/// # Errors
///
/// Fails if the schema cannot be used, as [`Schema::parse`] does.
///
/// ```
/// use mergus_contracts::check_against;
/// use serde_json::json;
///
/// let schema = r#"{"type": "object", "required": ["name"]}"#;
/// assert!(check_against(schema, &json!({"name": "shop"}))?.is_empty());
/// let violations = check_against(schema, &json!({}))?;
/// assert_eq!(violations[0].message, "the required property `name` is missing");
/// # Ok::<(), mergus_contracts::SchemaError>(())
/// ```
pub fn check_against(schema: &str, document: &Value) -> Result<Vec<Violation>, SchemaError> {
    Ok(Schema::parse(schema)?.validate(document))
}

impl Schema {
    /// Returns every violation of `value` against this schema, in document order; none when
    /// it is valid.
    ///
    /// ```
    /// use mergus_contracts::Schema;
    /// use serde_json::json;
    ///
    /// let schema = Schema::parse(r#"{"type": "array", "items": {"type": "string"}}"#)?;
    /// assert!(schema.validate(&json!(["a"])).is_empty());
    /// assert_eq!(schema.validate(&json!(["a", 1]))[0].pointer, "/1");
    /// # Ok::<(), mergus_contracts::SchemaError>(())
    /// ```
    pub fn validate(&self, value: &Value) -> Vec<Violation> {
        let mut violations = Vec::new();
        self.check(&self.root, value, "", &mut violations);
        violations
    }

    fn check(&self, node: &Node, value: &Value, pointer: &str, out: &mut Vec<Violation>) {
        let mut report = |message: Text| {
            out.push(Violation {
                pointer: pointer.to_owned(),
                message,
            });
        };
        if let Some(kind) = node.kind
            && !has_kind(value, kind)
        {
            report(text!("contracts-not-of-type", kind = kind_name(kind)));
        }
        if let Some(constant) = &node.constant
            && !same(value, constant)
        {
            report(text!(
                "contracts-not-the-constant",
                constant = constant.to_string()
            ));
        }
        if let Some(choices) = &node.choices
            && !choices.iter().any(|choice| same(value, choice))
        {
            report(text!("contracts-not-in-enum"));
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
                    message: text!("contracts-property-missing", name),
                });
            }
        }
        for (name, member) in members {
            let at = format!("{pointer}/{}", escape(name));
            match node.properties.get(name) {
                Some(schema) => self.check(schema, member, &at, out),
                None if node.closed => out.push(Violation {
                    pointer: at,
                    message: text!("contracts-property-not-allowed"),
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

/// Validates `manifest` against the `mergus_manifest` schema of its version, 1 with a semantic
/// model and 2 without one (MG-REQ-0220), then checks the format of
/// every member and that each `pin` has exactly the members of its `kind` (MG-REQ-0253.8).
///
/// # Errors
///
/// Fails as [`crate::validate`] does, and with [`EmitError::Invalid`] listing every member
/// whose format is wrong and every `pin` whose members do not match its `kind`.
///
/// ```
/// use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
/// use mergus_contracts::{read, validate_manifest};
///
/// let text = include_str!("../../../schemas/mergus_manifest/v1/valid/first_manifest.json");
/// let mut manifest: MergusManifest = read(&serde_json::from_str(text)?)?;
/// assert!(validate_manifest(&manifest).is_ok());
///
/// manifest.published_at = "yesterday".to_owned();
/// assert!(validate_manifest(&manifest).is_err());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn validate_manifest(manifest: &MergusManifest) -> Result<ValidDocument, EmitError> {
    let schema = if manifest.contract_version == i64::from(WithoutMetrics::VERSION) {
        WithoutMetrics::SCHEMA
    } else {
        MergusManifest::SCHEMA
    };
    let valid = crate::emit::validate_with(manifest, schema)?;
    let mut out = Vec::new();
    let value = valid.value();
    use Format::{Hash, Id, NonEmpty, Time, Version};
    let root = [
        ("manifest_id", Id),
        ("previous_manifest_id", Id),
        ("run_id", Id),
        ("published_at", Time),
        ("readable_until", Time),
        ("previous_hash", Hash),
        ("hash", Hash),
    ];
    check_formats(value, "", &root, &mut out);
    for document in ["schema_document_id", "state_document_id"] {
        let members = [("origin", NonEmpty), ("snapshot", Version)];
        check_formats(
            &value[document],
            &format!("/{document}"),
            &members,
            &mut out,
        );
    }
    for (index, catalog) in entries(value, "catalogs") {
        let at = format!("/catalogs/{index}");
        check_formats(catalog, &at, &[("snapshot_id", Version)], &mut out);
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
    use Format::{Count, Duration, Time, Version};
    check_formats(
        table,
        at,
        &[("data_version", Version), ("row_count", Count)],
        out,
    );
    if VERSIONED_LEVELS.contains(&table["level"].as_str().unwrap_or_default()) {
        check_formats(table, at, &[("data_token", Version)], out);
    }
    check_presence(table, at, out);
    crate::manifest_pii::check_pii(table, at, out);
    let freshness = [("data_as_of", Time), ("fresh", Duration)];
    check_formats(
        &table["freshness"],
        &format!("{at}/freshness"),
        &freshness,
        out,
    );
    let counts = [("passed", Count), ("warned", Count), ("failed", Count)];
    check_formats(&table["quality"], &format!("{at}/quality"), &counts, out);
    let at = format!("{at}/pin");
    check_formats(
        &table["pin"],
        &at,
        &[("snapshot_id", Version), ("version", Version)],
        out,
    );
    check_pin(&table["pin"], &at, out);
}

/// Checks that `pin` has exactly the members of its `kind` (MG-REQ-0253.2).
fn check_pin(pin: &Value, at: &str, out: &mut Vec<Violation>) {
    let kind = pin["kind"].as_str().unwrap_or_default();
    let Some((_, members)) = PIN_MEMBERS.iter().find(|(name, _)| *name == kind) else {
        return;
    };
    for (name, required) in *members {
        if *required && pin.get(*name).is_none() {
            out.push(violation(at, text!("contracts-pin-needs", kind, name)));
        }
    }
    for name in pin.as_object().into_iter().flat_map(|object| object.keys()) {
        if name != "kind" && !members.iter().any(|(member, _)| member == name) {
            let message = text!("contracts-pin-has-no", kind, name);
            out.push(violation(&format!("{at}/{name}"), message));
        }
    }
}

/// Checks the members a table entry lacks at its level, and that `data_version` is the
/// version its `pin` reads (MG-REQ-0253.7).
fn check_presence(table: &Value, at: &str, out: &mut Vec<Violation>) {
    let level = table["level"].as_str().unwrap_or_default();
    let mut absent: &[&str] = &[];
    if ["C", "C+"].contains(&level) {
        absent = &["data_version"];
    } else if level == "F" {
        absent = &["data_version", "data_token", "row_count"];
    }
    for member in absent {
        if table.get(*member).is_some() {
            let message = text!("contracts-level-has-no", level, member);
            out.push(violation(&format!("{at}/{member}"), message));
        }
    }
    if let Some(version) = table.get("data_version") {
        let pin = &table["pin"];
        if pin.get("snapshot_id") != Some(version) && pin.get("version") != Some(version) {
            let message = text!("contracts-not-the-pinned");
            out.push(violation(&format!("{at}/data_version"), message));
        }
    }
}

/// Checks the format of each listed member of `object` that is present.
fn check_formats(object: &Value, at: &str, members: &[(&str, Format)], out: &mut Vec<Violation>) {
    for (member, format) in members {
        check_format(object, at, member, *format, out);
    }
}

/// Checks the format of `object[member]`, when it is present.
fn check_format(object: &Value, at: &str, member: &str, format: Format, out: &mut Vec<Violation>) {
    let Some(value) = object.get(member) else {
        return;
    };
    let text = value.as_str().unwrap_or_default();
    let (valid, expected) = match format {
        Format::Id => (is_id(text), text!("contracts-form-trace")),
        Format::Time => (is_rfc3339_millis(text), text!("contracts-form-time")),
        Format::Hash => (
            text.strip_prefix("sha256:")
                .is_some_and(|hex| hex.len() == 64 && is_lower_hex(hex)),
            text!("contracts-form-hash"),
        ),
        Format::Version => (is_digits(text), text!("contracts-form-digits")),
        Format::Duration => (is_duration(text), text!("contracts-form-duration")),
        Format::NonEmpty => (!text.is_empty(), text!("contracts-form-non-empty")),
        Format::Count => (
            value.as_i64().is_some_and(|count| count >= 0) || value.is_u64(),
            text!("contracts-form-integer"),
        ),
    };
    if !valid {
        out.push(violation(
            &format!("{at}/{member}"),
            text!("contracts-not-of-form", expected),
        ));
    }
}

fn violation(pointer: &str, message: Text) -> Violation {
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
