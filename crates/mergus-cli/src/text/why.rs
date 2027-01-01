//! The lines of `why` (MG-REQ-0740.3).

use mergus_contracts::{Text, Value as Variable, text};
use serde_json::Value;

use super::{list, recorded};

/// The human output of the document `value`: one line per fact it has.
pub(super) fn lines(value: &Value) -> Vec<Text> {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let items = |key: &str| {
        let items = value.get(key).and_then(Value::as_array)?;
        Some(items.iter().filter_map(Value::as_str).collect::<Vec<_>>())
    };
    let reasons = items("reasons").map(|reasons| {
        if reasons.is_empty() {
            return text!("cli-none");
        }
        let reasons = reasons.into_iter().map(recorded).collect();
        text!("cli-row", parts = Variable::Listed(reasons, ", "))
    });
    let age = value.get("age_seconds").and_then(Value::as_i64);
    let facts = [
        Some(text!(
            "cli-model",
            model = text("model").unwrap_or_default()
        )),
        Some(text!(
            "cli-why-decision",
            decision = text("decision").unwrap_or("none")
        )),
        // MG-REQ-0757.4: what a run skips has the result that its inputs and its code give.
        (text("decision") == Some("skipped") && text("error_code").is_none())
            .then(|| text!("cli-why-unchanged")),
        text("run_id").map(|run_id| text!("cli-why-run", run_id)),
        reasons.map(|reasons| text!("cli-why-reasons", reasons)),
        items("changed_inputs").map(|inputs| text!("cli-why-changed", inputs = list(&inputs))),
        text("error_code").map(|code| text!("cli-why-error", code)),
        text("held_by").map(|by| text!("cli-why-held", by)),
        text("due_at").map(|at| text!("cli-why-due", at)),
        text("fresh").map(|fresh| text!("cli-why-fresh", fresh)),
        age.map(|age| text!("cli-why-age", age = format!("{age}s"))),
        text("data_as_of").map(|at| text!("cli-why-data", at)),
    ];
    let sources = value["sources"].as_array().into_iter().flatten();
    let facts = facts.into_iter().flatten();
    facts.chain(sources.map(source_line)).collect()
}

/// The line of the raw table `source` of the document.
fn source_line(source: &Value) -> Text {
    let or = |member: &str, missing: &'static str| {
        source[member]
            .as_str()
            .map_or_else(|| Text::new(missing), Text::verbatim)
    };
    text!(
        "cli-why-source",
        source = or("source", "cli-never"),
        table = or("table", "cli-never"),
        loaded_at = or("loaded_at", "cli-never"),
        watermark = or("watermark_after", "cli-none")
    )
}
