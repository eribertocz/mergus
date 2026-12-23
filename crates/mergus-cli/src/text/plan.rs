//! What `plan` made, as text for a person (MG-REQ-0746).

use std::fmt::Write as _;

use mergus_contracts::generated::mergus_events_v1::{Planned, Step};
use mergus_contracts::generated::mergus_plan_v1::Stale;

/// The file written and one line per step.
pub(super) fn steps(plan: &Planned, steps: &[Step]) -> String {
    let mut text = format!("plan {}: {}\n", plan.plan_id, plan.file);
    for step in steps {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{} {} ({})", step.action, step.model, step.reason);
    }
    text
}

/// One line per step whose sources a run extracts first (MG-REQ-0711.2), then each stale model
/// left out with the selector that includes it (MG-REQ-0717).
pub(super) fn others(extracted_first: &[String], stale_upstream: &[Stale]) -> String {
    let mut text = String::new();
    for model in extracted_first {
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            text,
            "{model}: a run extracts its sources first and may compute it"
        );
    }
    for stale in stale_upstream {
        let _ = writeln!(
            text,
            "stale upstream: {}; include it with `{}`",
            stale.model, stale.include
        );
    }
    text
}

/// One line per source with `raw = false` (MG-REQ-0517.2), the retention raw is expired with
/// when a source keeps raw (MG-REQ-0516.2), then what reading each source costs it
/// (MG-REQ-0432).
pub(super) fn sources(plan: &Planned) -> String {
    let mut text = String::new();
    for source in &plan.raw_off {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "source {source}: raw = false");
    }
    if let Some(retention) = &plan.raw_retention {
        let _ = writeln!(text, "raw retention: {retention}");
    }
    for impact in &plan.impacts {
        let _ = writeln!(text, "{}", impact.text);
    }
    text
}
