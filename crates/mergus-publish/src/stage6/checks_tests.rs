//! What the blocking tests say of each result in work (MG-REQ-0803.3).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use mergus_quality::{Action, Examples, Gate, TestResult};

use super::super::JudgedResults;
use super::super::duckdb_tests::{gold, planned, with_checks};
use super::super::tables::Tables;

/// A test of `model` with one failing row.
fn failing(model: &str, action: Action) -> TestResult {
    TestResult {
        model: model.to_owned(),
        test: "unique(id)".to_owned(),
        action,
        rule: None,
        failing_rows: 1,
        total_rows: 3,
        examples: Examples::NoKey,
    }
}

#[test]
fn mg_req_0803_3_only_a_blocking_test_fails_a_result_of_the_run() {
    let Some((lake, _)) = gold("stage6-judged") else {
        return;
    };
    let mut tables = Tables {
        planned: ["sales", "stock", "shops", "copied", "reused"]
            .map(planned)
            .into(),
        kept: Vec::new(),
        levels: BTreeMap::new(),
        crossed: BTreeSet::new(),
        lineage: BTreeMap::new(),
    };
    tables.planned[3].copied = true;
    tables.planned[4].reused = true;
    let gate = Gate::new(vec![
        failing("sales", Action::Block),
        failing("stock", Action::Warn),
        failing("reused", Action::Block),
    ]);
    let said = RefCell::new((Vec::new(), Vec::new()));
    let keep = |judged: &JudgedResults<'_>| {
        let passed = judged.passed.iter();
        let passed = passed.map(|(of, model)| format!("{model} {of}")).collect();
        *said.borrow_mut() = (
            passed,
            judged.failed.iter().map(ToString::to_string).collect(),
        );
        Ok(())
    };
    with_checks(&lake, &tables, &keep, |checks| checks.judge(&gate)).unwrap();
    let (passed, failed) = said.into_inner();
    assert_eq!(passed, ["stock sha256:stock", "shops sha256:shops"]);
    assert_eq!(failed, ["sha256:sales"]);

    let busy =
        |_: &JudgedResults<'_>| Err(mergus_contracts::Text::verbatim("the work zone is busy"));
    let failure = with_checks(&lake, &tables, &busy, |checks| checks.judge(&gate));
    assert_eq!(failure.unwrap_err().message, "the work zone is busy");
}
