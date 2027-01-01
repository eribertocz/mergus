//! The lines of `status` (MG-REQ-1121.5).

use mergus_contracts::time::parse_rfc3339;
use mergus_contracts::{Text, Value as Variable, text};
use serde_json::Value;

use super::{recorded, row};

/// What separates the columns of a line.
const GAP: &str = "  ";

/// The nanoseconds of a day.
const DAY: i128 = 86_400_000_000_000;

/// The human output of `document`: one line per table, its name padded to the longest,
/// its state and, when it has any, its reasons joined by `; ` (MG-REQ-1121.5) and its older inputs
/// (MG-REQ-0755.3); then the tables that raw lacks to be complete (MG-REQ-0754.3).
pub(super) fn lines(document: &Value) -> Vec<Text> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let tables = || document["tables"].as_array().into_iter().flatten();
    let width = tables()
        .map(|table| text(&table["name"]).chars().count())
        .max()
        .unwrap_or_default();
    let states = tables().map(|table| {
        let name = text(&table["name"]);
        let mut line = vec![
            Text::verbatim(format!("{name:<width$}")),
            text!("cli-health", state = text(&table["state"])),
        ];
        let reasons = table["reasons"].as_array().into_iter().flatten();
        let reasons: Vec<Text> = reasons.map(|reason| recorded(&text(reason))).collect();
        if !reasons.is_empty() {
            line.push(text!("cli-row", parts = Variable::Listed(reasons, "; ")));
        }
        line.extend(older(table));
        line.extend(trust(table));
        row(line, GAP)
    });
    states.chain(missing(document)).collect()
}

/// What the document of a table says of its lineage when it is not complete (MG-REQ-1129.5).
pub(super) fn trust(table: &Value) -> Option<Text> {
    let state = table["lineage"].as_str()?;
    let cause = recorded(table["lineage_cause"].as_str()?);
    Some(lineage(state, cause))
}

/// That the lineage of a table is `state`, `partial` or `none`, because of `cause`.
pub(super) fn lineage(state: &str, cause: Text) -> Text {
    match state {
        "none" => text!("cli-lineage-none", cause),
        _ => text!("cli-lineage-partial", cause),
    }
}

/// What the document of a table says of its inputs whose rows are of an earlier load than the
/// others (MG-REQ-0755.3).
pub(super) fn older(table: &Value) -> impl Iterator<Item = Text> {
    let older = table["older_inputs"].as_array().into_iter().flatten();
    older.map(|input| {
        let table = input["table"].as_str().unwrap_or_default();
        text!("cli-older", table, date = day(&input["loaded_at"]))
    })
}

/// The lines of the tables that raw lacks to be complete in `document`, and of the last raw that
/// was (MG-REQ-0754.3).
fn missing(document: &Value) -> Vec<Text> {
    let at = |value: &Value| value.as_str().and_then(parse_rfc3339);
    let tables = document["missing_tables"].as_array().into_iter().flatten();
    let mut lines: Vec<Text> = tables
        .map(|missing| {
            let since = at(&missing["failing_since"]).zip(at(&document["checked_at"]));
            let days = since.map_or(0, |(since, now)| (now - since) / DAY);
            let days = u64::try_from(days).unwrap_or_default();
            let table = missing["table"].as_str().unwrap_or_default();
            match missing["code"].as_str() {
                Some(code) => text!("cli-missing-code", table, code, days),
                None => text!("cli-missing", table, days),
            }
        })
        .collect();
    if !lines.is_empty() && document["raw_completed_at"].is_string() {
        lines.push(text!(
            "cli-raw-of",
            date = day(&document["raw_completed_at"])
        ));
    }
    lines
}

/// The day of the time `at`.
fn day(at: &Value) -> &str {
    at.as_str().and_then(|at| at.get(..10)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Language;
    use mergus_contracts::generated::mergus_events_v1::{Planned, Step, StepLineage};
    use serde_json::json;

    use crate::text::{of_document, plan, shown};

    /// `status`, `lineage` and `plan` say a lineage that is not complete, with its cause.
    #[test]
    fn mg_req_1129_5_a_lineage_that_is_not_complete_is_told() {
        let told = |document| shown(&of_document(&document), Language::English);
        let status = json!({"contract": "mergus_status", "tables": [
            {"name": "a", "state": "healthy", "lineage": "complete"},
            {"name": "b", "state": "healthy", "lineage": "partial", "lineage_cause": "x"},
            {"name": "c", "state": "healthy", "lineage": "none", "lineage_cause": "y"},
        ]});
        assert_eq!(
            told(status),
            "a  healthy\nb  healthy  partial lineage: x\nc  healthy  no lineage: y\n"
        );
        let tree = json!({"contract": "mergus_lineage", "direction": "upstream", "root": "b",
            "edges": [], "nodes": [{"id": "b", "version": {"data_version": "7"},
                "lineage": "none", "lineage_cause": "y"}]});
        let tree = told(tree);
        assert!(
            tree.contains("data_version 7") && tree.contains("no lineage: y"),
            "{tree}"
        );

        let plan = Planned {
            plan_id: "p".to_owned(),
            file: "p.json".to_owned(),
            impacts: Vec::new(),
            numbered: Vec::new(),
            raw_off: Vec::new(),
            raw_retention: None,
        };
        let step = |lineage| Step {
            model: "gold.a".to_owned(),
            action: "compute".to_owned(),
            reason: "r".to_owned(),
            lineage: Some(lineage),
            lineage_cause: Some("z".to_owned()),
        };
        let steps = [step(StepLineage::None), step(StepLineage::Partial)];
        let lines = shown(&plan::steps(&plan, &steps), Language::English);
        assert_eq!(
            lines,
            "plan p: p.json\ncompute gold.a (r)  no lineage: z\n\
             compute gold.a (r)  partial lineage: z\n"
        );
    }
}
