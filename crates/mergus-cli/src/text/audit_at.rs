//! The lines of `audit --at` (MG-REQ-1123.5).

use serde_json::Value;

/// What separates the words of a line.
const GAP: &str = "  ";

/// The human output of `document`: the manifest, the entry of the table, its tests and the
/// source loads, each `not retained` when retention removed them (MG-REQ-1123.3,
/// MG-REQ-1123.4).
pub(super) fn lines(document: &Value) -> String {
    let value = document;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let entry = &value["entry"];
    let mut lines = vec![format!(
        "manifest {}{GAP}published {}",
        text(&value["manifest_id"]),
        text(&value["published_at"])
    )];
    if value["withdrawn"] == true {
        lines[0].push_str(&format!("{GAP}withdrawn later"));
    }
    let mut table = format!(
        "table {}{GAP}physical {}",
        text(&value["table"]),
        text(&entry["physical"])
    );
    if let Some(version) = entry["data_version"].as_str() {
        table.push_str(&format!("{GAP}data_version {version}"));
    }
    lines.push(table);
    lines.push(members("freshness", &entry["freshness"]));
    lines.push(members("quality", &entry["quality"]));
    lines.push(members("health", &entry["health"]));
    let retained = value["retained"] == true;
    let rows = |key: &str| value[key].as_array().cloned().unwrap_or_default();
    if !retained {
        lines.push("tests: not retained".to_owned());
        lines.push("loads: not retained".to_owned());
    }
    for test in rows("quality") {
        lines.push(format!(
            "test {}{GAP}{}",
            text(&test["test"]),
            members("", &test).trim_start()
        ));
    }
    for load in rows("loads") {
        lines.push(format!(
            "load {}{GAP}{}",
            text(&load["table"]),
            members("", &load).trim_start()
        ));
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// `label`, then each member of `object` but `test` and `table` as `name value`, after
/// two spaces.
fn members(label: &str, object: &Value) -> String {
    let mut line = label.to_owned();
    for (name, member) in object.as_object().into_iter().flatten() {
        if name == "test" || name == "table" {
            continue;
        }
        let shown = member
            .as_str()
            .map_or_else(|| member.to_string(), str::to_owned);
        line.push_str(&format!("{GAP}{name} {shown}"));
    }
    line
}
