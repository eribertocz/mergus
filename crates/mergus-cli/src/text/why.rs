//! The lines of `why` (MG-REQ-0740.3).

use serde_json::Value;

/// The human output of the document `value`: one line per fact it has.
pub(super) fn lines(value: &Value) -> String {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let list = |key: &str| {
        value.get(key).and_then(Value::as_array).map(|items| {
            let items: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            if items.is_empty() {
                "none".to_owned()
            } else {
                items.join(", ")
            }
        })
    };
    let mut lines = vec![format!("model: {}", text("model").unwrap_or_default())];
    let mut push = |label: &str, found: Option<String>| {
        if let Some(found) = found {
            lines.push(format!("{label}: {found}"));
        }
    };
    push(
        "decision",
        Some(text("decision").unwrap_or("none").to_owned()),
    );
    push("run", text("run_id").map(str::to_owned));
    push("reasons", list("reasons"));
    push("changed inputs", list("changed_inputs"));
    push("error", text("error_code").map(str::to_owned));
    push("held by", text("held_by").map(str::to_owned));
    push("due at", text("due_at").map(str::to_owned));
    push("fresh", text("fresh").map(str::to_owned));
    push(
        "age",
        value
            .get("age_seconds")
            .and_then(Value::as_i64)
            .map(|age| format!("{age}s")),
    );
    push("data as of", text("data_as_of").map(str::to_owned));
    lines.extend(source_lines(value));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// One line per raw table of the document `value`.
fn source_lines(value: &Value) -> Vec<String> {
    let sources = value["sources"].as_array().into_iter().flatten();
    sources
        .map(|source| {
            let field = |key: &str| source[key].as_str().unwrap_or("never");
            format!(
                "source {}.{}: loaded at {}, watermark after {}",
                field("source"),
                field("table"),
                field("loaded_at"),
                source["watermark_after"].as_str().unwrap_or("none"),
            )
        })
        .collect()
}
