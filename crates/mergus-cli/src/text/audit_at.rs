//! The lines of `audit --at` (MG-REQ-1123.5).

use mergus_contracts::{Text, text};
use serde_json::Value;

use super::{row, written};

/// What separates the words of a line.
const GAP: &str = "  ";

/// The human output of `document`: the manifest, the entry of the table, its tests and the
/// source loads, each `not retained` when retention removed them (MG-REQ-1123.3,
/// MG-REQ-1123.4).
pub(super) fn lines(document: &Value) -> Vec<Text> {
    let entry = &document["entry"];
    let mut manifest = vec![text!(
        "cli-at-manifest",
        manifest = written(&document["manifest_id"]),
        published_at = written(&document["published_at"])
    )];
    if document["withdrawn"] == true {
        manifest.push(text!("cli-at-withdrawn"));
    }
    let mut table = vec![text!(
        "cli-at-table",
        table = written(&document["table"]),
        physical = written(&entry["physical"])
    )];
    if let Some(version) = entry["data_version"].as_str() {
        table.push(Text::verbatim(format!("data_version {version}")));
    }
    let of = |key: &'static str, member: &str| line(Text::new(key), &entry[member]);
    let mut lines = vec![
        row(manifest, GAP),
        row(table, GAP),
        of("cli-at-freshness", "freshness"),
        of("cli-at-quality", "quality"),
        of("cli-at-health", "health"),
    ];
    if document["retained"] != true {
        lines.push(text!("cli-at-no-tests"));
        lines.push(text!("cli-at-no-loads"));
    }
    let rows = |member: &str| document[member].as_array().into_iter().flatten();
    for test in rows("quality") {
        lines.push(line(
            text!("cli-at-test", test = written(&test["test"])),
            test,
        ));
    }
    for load in rows("loads") {
        lines.push(line(
            text!("cli-at-load", table = written(&load["table"])),
            load,
        ));
    }
    lines
}

/// `label`, then each member of `object` but `test` and `table` as `name value`, by the names
/// of the contract, after two spaces.
fn line(label: Text, object: &Value) -> Text {
    let members = object.as_object().into_iter().flatten();
    let members = members
        .filter(|(name, _)| *name != "test" && *name != "table")
        .map(|(name, member)| {
            let shown = member
                .as_str()
                .map_or_else(|| member.to_string(), str::to_owned);
            Text::verbatim(format!("{name} {shown}"))
        });
    row(std::iter::once(label).chain(members).collect(), GAP)
}
