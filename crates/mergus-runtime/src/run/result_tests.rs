//! The tests stage 5 runs on the result of each model stage 6 does not test, as soon as it is
//! computed (MG-REQ-0803.3), and which models go first for them (MG-REQ-0803.4).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_ports::SessionLimit;
use mergus_quality::TestResult;
use serde_json::{Map, Value};

use super::{CancelToken, StepFailure};
use crate::QualityRecord;

/// One quality output of the tests of a result.
#[derive(Clone, Debug, PartialEq)]
pub enum ResultRecord {
    /// A test ended (MG-REQ-0813).
    Test(TestResult),
    /// The sample of the rows that fail the test `test` of `model` (MG-REQ-0815.3).
    FailingRows {
        /// The model.
        model: String,
        /// The `checks` entry, as written.
        test: String,
        /// The rows, each a JSON object with one member per column.
        rows: Vec<Map<String, Value>>,
    },
}

impl ResultRecord {
    /// The output, as stage 6 reports its own.
    #[must_use]
    pub fn quality(&self) -> QualityRecord<'_> {
        match self {
            Self::Test(result) => QualityRecord::Test(result),
            Self::FailingRows { model, test, rows } => {
                QualityRecord::FailingRows { model, test, rows }
            }
        }
    }
}

/// The result to test.
#[derive(Clone, Copy, Debug)]
pub struct TestedResult<'a> {
    /// The model.
    pub model: &'a str,
    /// Its rows, an Arrow IPC file.
    pub rows: &'a Path,
    /// The rows of each other model its tests name that has a result, by name.
    pub named: &'a BTreeMap<String, PathBuf>,
    /// The models its tests name that read it, so that they are computed after it.
    pub later: &'a BTreeSet<String>,
    /// Whether the tests that name a model of `later` run, and only they; the others otherwise.
    pub last: bool,
    /// The run's cancel token.
    pub cancel: &'a CancelToken,
    /// The limit of the DuckDB session of the tests: the share of one model (MG-REQ-0716).
    pub session: Option<SessionLimit>,
}

/// What the tests of a result found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultVerdict {
    /// Their outputs, in order.
    pub records: Vec<ResultRecord>,
    /// The failure of the step when a blocking test failed.
    pub blocked: Option<StepFailure>,
}

/// The tests of the results of stage 5.
pub trait ResultTests: Send + Sync {
    /// The other models the tests of `model` name; none for a model stage 5 does not test.
    fn named(&self, model: &str) -> BTreeSet<String>;

    /// Whether the result of `model` has blocking tests that stage 6 runs, not stage 5.
    fn left(&self, model: &str) -> bool;

    /// Runs the tests of `tested`.
    ///
    /// # Errors
    ///
    /// Fails when the result cannot be read or a test cannot be computed.
    fn run(&self, tested: &TestedResult<'_>) -> Result<ResultVerdict, StepFailure>;
}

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
