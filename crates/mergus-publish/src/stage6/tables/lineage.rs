//! Which models each model of a plan reads.

use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::Plan;

/// The direct upstream models of each model of `plan`.
pub(super) fn lineage(plan: &Plan) -> BTreeMap<String, Vec<String>> {
    let models: BTreeSet<&str> = plan
        .document()
        .steps
        .iter()
        .map(|step| step.model.as_str())
        .collect();
    plan.document()
        .steps
        .iter()
        .map(|step| {
            let upstream = step
                .inputs
                .iter()
                .filter(|input| models.contains(input.as_str()))
                .cloned()
                .collect();
            (step.model.clone(), upstream)
        })
        .collect()
}
