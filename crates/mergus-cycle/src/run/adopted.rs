//! The plan a run adopted, with the results that are not in work (MG-REQ-0707.2).

use std::collections::BTreeMap;
use std::path::PathBuf;

use mergus_plan::Plan;
use mergus_publish::ResultTests;

/// A plan whose obsolete candidates [`super::Run::adopt`] deleted: the only way to stage 5.
pub struct Adopted<'p> {
    plan: &'p Plan,
    pinned: BTreeMap<String, PathBuf>,
    tests: Option<&'p dyn ResultTests>,
}

impl<'p> Adopted<'p> {
    /// `plan`, adopted, with nothing pinned.
    pub(super) fn new(plan: &'p Plan) -> Self {
        Self {
            plan,
            pinned: BTreeMap::new(),
            tests: None,
        }
    }

    /// The result files pinned, by model.
    #[must_use]
    pub fn pinned(&self) -> &BTreeMap<String, PathBuf> {
        &self.pinned
    }

    /// The tests of the results stage 6 does not test.
    pub(super) fn tests(&self) -> Option<&'p dyn ResultTests> {
        self.tests
    }

    /// The plan.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        self.plan
    }

    /// The plan with `pinned` too, the result file of each skipped model read pinned from
    /// another environment's manifest (MG-REQ-1203.2) or from the raw store (MG-REQ-0526.3), by
    /// model: a skipped step without a complete candidate gives its readers that file, and so
    /// does a model the plan leaves out (MG-REQ-0717.1).
    #[must_use]
    pub fn with_pinned(mut self, pinned: BTreeMap<String, PathBuf>) -> Self {
        self.pinned.extend(pinned);
        self
    }

    /// The plan with `tests`, those of the results stage 6 does not test, run as soon as each
    /// is computed (MG-REQ-0803.3).
    #[must_use]
    pub fn with_tests(mut self, tests: &'p dyn ResultTests) -> Self {
        self.tests = Some(tests);
        self
    }
}
