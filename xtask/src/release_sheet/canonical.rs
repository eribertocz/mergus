//! Builds JSON values and writes them as canonical JSON (MG-REQ-0208).

use std::fmt::Write as _;

use crate::json::Json;

/// A string value.
pub(super) fn text(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

/// An integer value.
pub(super) fn integer(value: u64) -> Json {
    Json::Number(value.to_string())
}

/// An array of strings.
pub(super) fn texts(values: &[&str]) -> Json {
    Json::Array(values.iter().map(|value| text(*value)).collect())
}

/// An object with the given members.
pub(super) fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(
        members
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

/// Writes `value` as canonical JSON (RFC 8785): no space, and the members of each object
/// sorted by the UTF-16 code units of their names. The sheet has only integers, whose text
/// is already canonical.
pub(super) fn write(value: &Json) -> String {
    let mut out = String::new();
    append(value, &mut out);
    out
}

fn append(value: &Json, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Json::Number(digits) => out.push_str(digits),
        Json::String(value) => quote(value, out),
        Json::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                append(item, out);
            }
            out.push(']');
        }
        Json::Object(members) => {
            let mut sorted: Vec<&(String, Json)> = members.iter().collect();
            sorted.sort_by_key(|(name, _)| name.encode_utf16().collect::<Vec<u16>>());
            out.push('{');
            for (index, (name, member)) in sorted.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                quote(name, out);
                out.push(':');
                append(member, out);
            }
            out.push('}');
        }
    }
}

fn quote(value: &str, out: &mut String) {
    out.push('"');
    for letter in value.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            control if control < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}
