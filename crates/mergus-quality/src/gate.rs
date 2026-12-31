//! The decision of step 1 of stage 6 on the results of every test (MG-REQ-0803), and the
//! message of a blocking failure (MG-REQ-0816).

use mergus_contracts::{Text, text};

use crate::Action;

/// The code of a publication blocked by a failing test (MG-REQ-0803).
pub const BLOCKED: &str = "MG-0804";

/// The code of a publication blocked because a table breaks what its declaration promises
/// (MG-REQ-0600.4).
pub const BROKEN: &str = "MG-0660";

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
    /// The test judges the whole table.
    WholeTable,
}

/// The result of one test on the candidate of one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestResult {
    /// The model.
    pub model: String,
    /// The TOML of the test alone (MG-REQ-0806.5).
    pub test: String,
    /// The action of its prefix.
    pub action: Action,
    /// The rule of Pauta that a failure breaks: its [`crate::Test::rule`].
    pub rule: Option<&'static str>,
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

    /// What a failed test tells: its model, its rows and what names the failing ones.
    fn failure(&self) -> Text {
        let failed = match &self.examples {
            Examples::WholeTable => text!("quality-failed-table"),
            Examples::NoKey => text!("quality-failed-no-key"),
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

    /// The code of a gate that blocks: [`BROKEN`] when the first failing test is of the
    /// declaration of its model, else [`BLOCKED`].
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self.rule() {
            Some(_) => BROKEN,
            None => BLOCKED,
        }
    }

    /// The rule of Pauta that the first failing test breaks, when it is one of a declaration.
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
    use super::{Action, BLOCKED, BROKEN, Examples, Gate, TestResult};

    #[test]
    fn mg_req_0816_a_failed_test_names_its_rows_or_its_table() {
        let of = |rule: Option<&'static str>, examples: Examples| {
            let gate = Gate::new(vec![TestResult {
                model: "orders".to_owned(),
                test: "unique(id)".to_owned(),
                action: Action::Block,
                rule,
                failing_rows: 2,
                total_rows: 9,
                examples,
            }]);
            let code = if rule.is_some() { BROKEN } else { BLOCKED };
            assert_eq!((gate.code(), gate.rule()), (code, rule));
            gate.message(None).unwrap().to_string()
        };
        let said = |examples: Examples| of(None, examples);
        let broken = of(Some("T207"), Examples::NoKey);
        assert!(broken.contains("T207: test `unique(id)`"), "{broken}");
        let keys = Examples::Keys(vec!["7".to_owned(), "8".to_owned()]);
        for (examples, expected) in [
            (keys, "failed on 2 of 9 rows; example keys: 7, 8"),
            (
                Examples::NoKey,
                "failed on 2 of 9 rows; the model has no key",
            ),
            (
                Examples::WholeTable,
                "failed: the test judges the whole table",
            ),
        ] {
            let said = said(examples);
            let expected = format!("test `unique(id)` of `orders` {expected}");
            assert!(said.contains(&expected), "{said}");
        }
        let unnamed = said(Examples::Keys(Vec::new()));
        assert!(unnamed.contains("failed on 2 of 9 rows"), "{unnamed}");
        assert!(!unnamed.contains("example keys"), "{unnamed}");
    }
}
