//! What stage 5 asks to test the result of each model stage 6 does not test, as soon as it is
//! computed (MG-REQ-0803.3).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, SessionLimit};
use mergus_quality::TestResult;
use serde_json::{Map, Value};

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
