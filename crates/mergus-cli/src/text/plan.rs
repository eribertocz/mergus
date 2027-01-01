//! What `plan` made, as text for a person (MG-REQ-0746).

use mergus_contracts::generated::mergus_events_v1::{Planned, SourceImpact, Step, StepLineage};
use mergus_contracts::generated::mergus_plan_v1::Stale;
use mergus_contracts::{Text, text};

use super::{recorded, row};

/// The file written and one line per step, which says a lineage that is not complete
/// (MG-REQ-1129.5), then that nothing changed when nothing is to compute
/// (MG-REQ-0757.4).
pub(super) fn steps(plan: &Planned, steps_of: &[Step]) -> Vec<Text> {
    let file = text!("cli-plan", id = &plan.plan_id, file = &plan.file);
    let steps = steps_of.iter().map(|step| {
        let (action, model, reason) = (&step.action, &step.model, &step.reason);
        let line = Text::verbatim(format!("{action} {model} ({reason})"));
        let trust = step.lineage_cause.as_ref().map(|cause| {
            let state = match step.lineage {
                Some(StepLineage::None) => "none",
                _ => "partial",
            };
            super::status::lineage(state, recorded(cause))
        });
        row(std::iter::once(line).chain(trust).collect(), "  ")
    });
    let nothing = !steps_of.is_empty() && steps_of.iter().all(|step| step.action == "skip");
    let nothing = nothing.then(|| text!("cli-plan-unchanged"));
    std::iter::once(file).chain(steps).chain(nothing).collect()
}

/// One line per step whose sources a run extracts first (MG-REQ-0711.2), then each stale model
/// left out with the selector that includes it (MG-REQ-0717).
pub(super) fn others(extracted_first: &[String], stale_upstream: &[Stale]) -> Vec<Text> {
    let extracted = extracted_first.iter();
    let extracted = extracted.map(|model| text!("cli-plan-extracted-first", model));
    let stale = stale_upstream.iter().map(|stale| {
        let Stale { model, include, .. } = stale;
        text!("cli-plan-stale", model, include)
    });
    extracted.chain(stale).collect()
}

/// One line per source with `raw = false` (MG-REQ-0517.2), the retention raw is expired with
/// when a source keeps raw (MG-REQ-0516.2), then what reading each source costs it
/// (MG-REQ-0432).
pub(super) fn sources(plan: &Planned) -> Vec<Text> {
    let off = plan.raw_off.iter();
    let off = off.map(|source| text!("cli-plan-raw-off", source));
    let retention = plan.raw_retention.iter();
    let retention = retention.map(|retention| text!("cli-plan-raw-retention", retention));
    let impacts = plan.impacts.iter().map(impact);
    off.chain(retention).chain(impacts).collect()
}

/// The line of `impact`, whose parts are messages too.
fn impact(impact: &SourceImpact) -> Text {
    let unknown = || text!("source-impact-unknown-value");
    let rows = impact.estimated_rows;
    let rows = rows.map_or_else(unknown, |rows| text!("source-impact-rows", rows));
    let index = impact.index.as_deref();
    let index = index.map_or_else(unknown, Text::verbatim);
    recorded(&impact.text)
        .with("rows", rows)
        .with("index", index)
}
