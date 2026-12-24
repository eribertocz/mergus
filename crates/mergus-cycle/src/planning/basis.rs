//! What the plans of a run are made of, among it the results in work they may take.

use std::collections::BTreeSet;

use mergus_plan::{Plan, PlanRequest};
use mergus_project::ReadProject;

use super::unplanned;
use crate::{Found, Stop, plan_project};

/// What the plans of a run are made of.
pub(crate) struct Basis {
    /// Its available results are the proved ones of `found`.
    pub(crate) request: PlanRequest,
    /// The results in work that a plan may take.
    found: Found,
}

impl Basis {
    /// That of `request` and of the results `found` in work.
    pub(crate) fn new(mut request: PlanRequest, found: Found) -> Self {
        request.available.extend(found.proved.iter().cloned());
        Self { request, found }
    }

    /// Stage 3: the plan for `read`. A result whose blocking tests did not pass yet is in it only
    /// when its run, which publishes when `publishes` says so, tests it (MG-REQ-0803.3).
    ///
    /// # Errors
    ///
    /// Stops with the diagnostics of a refresh that cannot be planned.
    pub(crate) fn plan(
        &self,
        read: &ReadProject,
        publishes: impl Fn(&Plan) -> bool,
    ) -> Result<Plan, Stop> {
        let make = |available: &_| plan_project(read, &self.request, available);
        let made = self.found.plan(publishes, make);
        made.map_err(|error| unplanned(read, error))
    }

    /// Takes the results `damaged`, whose rows are not those of their checksum, from every later
    /// plan (MG-REQ-0707.1).
    pub(crate) fn drop_damaged(&mut self, damaged: &BTreeSet<String>) {
        let found = &mut self.found;
        let available = &mut self.request.available;
        for results in [available, &mut found.proved, &mut found.unproved] {
            results.retain(|fingerprint| !damaged.contains(fingerprint));
        }
    }
}
