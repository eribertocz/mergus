//! The decision of step 1 of stage 6 on the results of every test (MG-REQ-0803), and the
//! message of a blocking failure (MG-REQ-0816).

use mergus_contracts::{Text, text};

use crate::Action;

/// The code of a publication blocked because a table breaks what its declaration promises
/// (MG-REQ-0600.4, MG-REQ-0803).
pub const BROKEN: &str = "MG-0660";

/// How one test ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Outcome {
    /// No row failed.
    Passed,
    /// A check that only warns found something: the table is published with the warning.
    Warned,
    /// A check that blocks found something: nothing is published.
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
    /// The model has no `key`.
    NoKey,
    /// The check is a query, whose rows are the bad ones.
    Query,
    /// The test judges the whole table.
    WholeTable,
}

/// The result of one test on the candidate of one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestResult {
    /// The model.
    pub model: String,
    /// The check as its file writes it, on one line (MG-REQ-0808.2).
    pub test: String,
    /// What it does when it finds something.
    pub action: Action,
    /// The rule of Pauta that a failure breaks: its [`crate::Test::rule`].
    pub rule: Option<&'static str>,
    /// The rows that fail it, its violations; for a test that judges the whole table, 1
    /// when the table fails it and 0 otherwise.
    pub failing_rows: i64,
    /// The rows of the table, `checked_rows` (MG-REQ-0816.2).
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

    /// What a failed test tells: its model, its rows and what names the failing ones.
    fn failure(&self) -> Text {
        let failed = match &self.examples {
            Examples::WholeTable => text!("quality-failed-table"),
            Examples::NoKey => text!("quality-failed-no-key"),
            Examples::Query => text!("quality-failed-query", count = self.failing_rows),
            Examples::Keys(keys) if !keys.is_empty() => {
                text!("quality-failed-keys", keys = keys.join(", "))
            }
            Examples::Keys(_) => text!("quality-failed"),
        };
        let failed = failed.with("test", &self.test).with("model", &self.model);
        let failed = if self.examples == Examples::WholeTable {
            failed
        } else {
            failed
                .with("failing", self.failing_rows)
                .with("total", self.total_rows)
        };
        match self.rule {
            Some(rule) => text!("quality-broken", rule, failed),
            None => failed,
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

    /// The rule of Pauta that the first failing check breaks.
    #[must_use]
    pub fn rule(&self) -> Option<&'static str> {
        self.failures().next().and_then(|failure| failure.rule)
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
    pub fn message(&self, visible: Option<&str>) -> Option<Text> {
        let failures: Vec<Text> = self.failures().map(TestResult::failure).collect();
        if failures.is_empty() {
            return None;
        }
        let outcome = visible.map_or_else(
            || text!("quality-nothing-before"),
            |manifest| text!("quality-manifest-stays", manifest),
        );
        Some(text!("quality-blocked", failures, outcome))
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Examples, Gate, TestResult};

    #[test]
    fn mg_req_0816_a_failed_test_names_its_rows_or_its_table() {
        let said = |examples: Examples| {
            let gate = Gate::new(vec![TestResult {
                model: "orders".to_owned(),
                test: "key: [id]".to_owned(),
                action: Action::Block,
                rule: Some("T207"),
                failing_rows: 2,
                total_rows: 9,
                examples,
            }]);
            assert_eq!(gate.rule(), Some("T207"));
            gate.message(None).unwrap().to_string()
        };
        let keys = Examples::Keys(vec!["7".to_owned(), "8".to_owned()]);
        for (examples, expected) in [
            (keys, "failed on 2 of 9 rows; example keys: 7, 8"),
            (
                Examples::NoKey,
                "failed on 2 of 9 rows; the model has no key",
            ),
            (Examples::Query, "failed: its query returned 2 rows"),
            (
                Examples::WholeTable,
                "failed: the check judges the whole table",
            ),
        ] {
            let said = said(examples);
            let expected = format!("T207: check `key: [id]` of `orders` {expected}");
            assert!(said.contains(&expected), "{said}");
        }
        let unnamed = said(Examples::Keys(Vec::new()));
        assert!(unnamed.contains("failed on 2 of 9 rows"), "{unnamed}");
        assert!(!unnamed.contains("example keys"), "{unnamed}");
    }
}
