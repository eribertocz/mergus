//! The decision of step 1 of stage 6 on the results of every test (MG-REQ-0803), and the
//! message of a blocking failure (MG-REQ-0816).

use std::fmt::Write as _;

use crate::Action;

/// The code of a publication blocked by a failing test (MG-REQ-0803).
pub const BLOCKED: &str = "MG-0804";

/// How one test ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Outcome {
    /// No row failed.
    Passed,
    /// Rows failed a `warn` test: the table is published with the warning.
    Warned,
    /// Rows failed a test without prefix or with `block`: nothing is published.
    Failed,
}

impl Outcome {
    /// The `status` of its `quality_result` event (`contracts/events.md`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Warned => "warned",
            Self::Failed => "failed",
        }
    }
}

/// What names the failing rows of a test in the message of a blocked run (MG-REQ-0816.1,
/// MG-REQ-0816.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Examples {
    /// Up to three keys of failing rows, in the order of the key; empty when none failed.
    Keys(Vec<String>),
    /// The model has neither a `key` option nor a `unique` test.
    NoKey,
    /// `row_count_change` or `freshness`: the test judges the whole table.
    WholeTable,
}

/// The result of one test on the candidate of one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestResult {
    /// The model.
    pub model: String,
    /// The `checks` entry, as written.
    pub test: String,
    /// The action of its prefix.
    pub action: Action,
    /// The rows that fail it, its violations; for a test that judges the whole table, 1
    /// when the table fails it and 0 otherwise.
    pub failing_rows: i64,
    /// The rows it read, `checked_rows` (MG-REQ-0816.2).
    pub total_rows: i64,
    /// What names its failing rows.
    pub examples: Examples,
}

impl TestResult {
    /// How the test ended.
    #[must_use]
    pub fn outcome(&self) -> Outcome {
        match (self.failing_rows > 0, self.action) {
            (false, _) => Outcome::Passed,
            (true, Action::Warn) => Outcome::Warned,
            (true, Action::Block) => Outcome::Failed,
        }
    }
}

/// The number of tests of one model that passed, warned and failed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Tests that passed.
    pub passed: u32,
    /// `warn` tests that failed.
    pub warned: u32,
    /// Blocking tests that failed.
    pub failed: u32,
}

/// The results of every test of a run, in the order they ran.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    results: Vec<TestResult>,
}

impl Gate {
    /// The gate of `results`.
    #[must_use]
    pub fn new(results: Vec<TestResult>) -> Self {
        Self { results }
    }

    /// The results, in the order they ran.
    #[must_use]
    pub fn results(&self) -> &[TestResult] {
        &self.results
    }

    /// The results of the blocking tests that failed, in order.
    pub fn failures(&self) -> impl Iterator<Item = &TestResult> {
        self.results
            .iter()
            .filter(|result| result.outcome() == Outcome::Failed)
    }

    /// Whether a blocking test failed, so that the run publishes nothing (MG-REQ-0803).
    #[must_use]
    pub fn blocks(&self) -> bool {
        self.failures().next().is_some()
    }

    /// The tally of the tests of `model`; `None` when it has no test.
    #[must_use]
    pub fn tally(&self, model: &str) -> Option<Tally> {
        let mut tally = None;
        for result in self.results.iter().filter(|result| result.model == model) {
            let counts: &mut Tally = tally.get_or_insert_with(Tally::default);
            match result.outcome() {
                Outcome::Passed => counts.passed += 1,
                Outcome::Warned => counts.warned += 1,
                Outcome::Failed => counts.failed += 1,
            }
        }
        tally
    }

    /// The message of a blocked publication (MG-REQ-0816): each failing test with its
    /// model, its failing and total row counts and up to three example keys, or that the
    /// model has no key, or that the test judges the whole table; then the manifest that
    /// stays visible, `visible`, or that none does. `None` when nothing blocks.
    #[must_use]
    pub fn message(&self, visible: Option<&str>) -> Option<String> {
        let mut message = String::new();
        for result in self.failures() {
            let _ = write!(
                message,
                "test `{}` of `{}` failed",
                result.test, result.model
            );
            match &result.examples {
                Examples::WholeTable => message.push_str(": the test judges the whole table"),
                examples => {
                    let _ = write!(
                        message,
                        " on {} of {} rows",
                        result.failing_rows, result.total_rows
                    );
                    match examples {
                        Examples::Keys(keys) if !keys.is_empty() => {
                            let _ = write!(message, "; example keys: {}", keys.join(", "));
                        }
                        Examples::NoKey => message.push_str("; the model has no key"),
                        _ => {}
                    }
                }
            }
            message.push('\n');
        }
        if message.is_empty() {
            return None;
        }
        match visible {
            Some(manifest) => {
                let _ = write!(
                    message,
                    "nothing was published: manifest `{manifest}` stays visible"
                );
            }
            None => message.push_str("nothing was published: no version was published before"),
        }
        Some(message)
    }
}
