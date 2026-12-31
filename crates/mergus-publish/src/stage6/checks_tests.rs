//! What the blocking tests say of each result in work (MG-REQ-0803.3).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::VersionRef;
use mergus_quality::{Action, Examples, Gate, TestResult};

use super::super::JudgedResults;
use super::super::duckdb_tests::{gold, planned, with_checks};
use super::super::tables::Tables;
use crate::PublicationChecks as _;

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

#[test]
fn mg_req_1209_1_a_table_written_since_a_version_is_not_unchanged() {
    let Some((lake, written)) = gold("stage6-unchanged") else {
        return;
    };
    let tables = Tables {
        planned: Vec::new(),
        kept: Vec::new(),
        levels: BTreeMap::new(),
        crossed: BTreeSet::new(),
        lineage: BTreeMap::new(),
    };
    // The next snapshot holds one more order.
    let next: u64 = written.as_str().parse().unwrap();
    let next = VersionRef::new((next + 1).to_string());
    with_checks(&lake, &tables, &|_| Ok(()), |checks| {
        let mut unchanged = |version| checks.unchanged_since("gold.sales__1", &written, version);
        assert!(unchanged(&written).unwrap());
        assert!(!unchanged(&next).unwrap());
    });
}
