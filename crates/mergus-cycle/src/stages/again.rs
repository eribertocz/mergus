//! The plans a run makes after the first one: with what the extractions left (MG-REQ-0704.3), and
//! without the results kept in work whose rows are damaged (MG-REQ-0707.1).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_load::RunInputs;
use mergus_plan::Plan;
use mergus_publish::TestPlan;

use super::{RunProgress, Stage, tested};
use crate::planning::{Basis, Left, last_tokens, results};
use crate::{Stop, needed_results};

/// What makes the plan of a run again.
pub(super) struct Again<'r, 's, 'a, 'w, P> {
    pub(super) stage: &'r Stage<'s, 'a>,
    /// What the last plan was made of.
    pub(super) basis: &'r mut Basis,
    /// The tests of the run.
    pub(super) tests: &'r TestPlan,
    pub(super) progress: &'r mut P,
    /// The inputs whose extractions ended.
    pub(super) inputs: &'r RunInputs<'w>,
}

impl<P: RunProgress> Again<'_, '_, '_, '_, P> {
    /// The plan with the raw tokens the extractions left, and the result of each model it reads
    /// and leaves out, of the fingerprint it has now (MG-REQ-0711.2, MG-REQ-0717.1): one `left`
    /// holds may be old.
    pub(super) fn plan(&mut self, left: &Left) -> Result<(Plan, Left), Stop> {
        let stage = self.stage;
        let mut tokens = last_tokens(&stage.context.ports, stage.read)?;
        let direct = self.inputs.direct_tokens();
        for (table, token) in &mut tokens {
            if let Some(own) = direct.get(&table.to_lowercase()) {
                *token = Some(own.clone());
            }
        }
        self.basis.request.versions = tokens;
        let publishes = |plan: &Plan| tested::publishes(stage, plan);
        let plan = self.basis.plan(stage.read, publishes)?;
        self.progress.planned(&plan, stage.read);
        let tests = tested::of_plan(stage, self.tests, &plan);
        let now = results(stage, (&self.basis.request, &plan, &tests), left)?;
        Ok((plan, now))
    }

    /// The plan `made`, with the results of the models it leaves out, once every result kept in
    /// work that its computed steps, the tests or the publication read was checked: one whose
    /// rows do not match its checksum is deleted and the plan made again, which computes its
    /// model.
    pub(super) fn whole(&mut self, made: (Plan, Left)) -> Result<(Plan, Left), Stop> {
        let (mut plan, mut left) = made;
        let mut checked = BTreeSet::new();
        loop {
            let mut read = self.read(&plan, &left);
            read.retain(|fingerprint| checked.insert(fingerprint.clone()));
            let damaged = self.stage.cycle.verify(&read)?;
            if damaged.is_empty() {
                return Ok((plan, left));
            }
            self.basis.drop_damaged(&damaged);
            (plan, left) = self.plan(&left)?;
        }
    }

    /// The fingerprint of each result kept in work that the run of `plan` reads.
    fn read(&self, plan: &Plan, left: &Left) -> BTreeSet<String> {
        let mut needed = needed_results(plan);
        needed.extend(tested::of_plan(self.stage, self.tests, plan).named(plan));
        let mut read = tested::published(self.stage, plan);
        let steps = plan.document().steps.iter();
        let results = steps
            .filter(|step| step.action == StepAction::Skip)
            .map(|step| (&step.model, &step.fingerprint))
            .chain(&left.kept)
            .filter(|(model, _)| needed.contains(*model));
        read.extend(results.map(|(_, fingerprint)| fingerprint.clone()));
        read
    }
}
