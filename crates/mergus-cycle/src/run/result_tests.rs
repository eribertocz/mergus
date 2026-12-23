//! Which models go first for the tests stage 5 runs on its results (MG-REQ-0803.4).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_publish::ResultTests;

/// The models each tested step waits for, besides those it reads.
#[derive(Debug, Default)]
pub(super) struct TestOrder {
    /// By model, the computed models its tests name, which go first.
    pub(super) first: BTreeMap<String, BTreeSet<String>>,
    /// By model, the computed models its tests name that read it, or that wait for it already:
    /// the tests that name them wait for them.
    pub(super) later: BTreeMap<String, BTreeSet<String>>,
}

impl TestOrder {
    /// The order of the computed steps of `steps` for `tests`, in the order of the plan, so
    /// that the same plan always gives the same one.
    pub(super) fn of(steps: &[Step], tests: &dyn ResultTests) -> Self {
        let computed: BTreeMap<&str, &Step> = steps
            .iter()
            .filter(|step| step.action == StepAction::Compute)
            .map(|step| (step.model.as_str(), step))
            .collect();
        let mut order = Self::default();
        for step in steps {
            if !computed.contains_key(step.model.as_str()) {
                continue;
            }
            for named in tests.named(&step.model) {
                if named == step.model || !computed.contains_key(named.as_str()) {
                    continue;
                }
                let models = if order.waits(&computed, &named, &step.model) {
                    &mut order.later
                } else {
                    &mut order.first
                };
                models.entry(step.model.clone()).or_default().insert(named);
            }
        }
        order
    }

    /// Whether the step of `model` waits for that of `other`, directly or through others.
    fn waits(&self, computed: &BTreeMap<&str, &Step>, model: &str, other: &str) -> bool {
        let mut seen = BTreeSet::new();
        let mut pending = vec![model];
        while let Some(model) = pending.pop() {
            if model == other {
                return true;
            }
            let Some(step) = computed.get(model).filter(|_| seen.insert(model)) else {
                continue;
            };
            pending.extend(step.inputs.iter().map(String::as_str));
            let first = self.first.get(model).into_iter().flatten();
            pending.extend(first.map(String::as_str));
        }
        false
    }
}
