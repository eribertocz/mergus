//! The tests of the interface (MG-REQ-0167): their titles in `ui/tests/`, and the outcomes that
//! the check `ui` leaves in `ui/reports/`. The report runs no browser: where the check did not
//! run, those tests have no outcome, as one that is ignored.

use std::collections::BTreeMap;
use std::path::Path;

use super::sources::{Outcome, PREFIX, Test, note, rule_number};
use crate::failure::Failure;
use crate::json::Json;
use crate::workspace;

/// The ends of the names of the files with tests: of units and of the browser.
const SUFFIXES: [&str; 2] = [".test.ts", ".spec.ts"];

/// What comes before the title of a test.
const CALLS: [&str; 3] = ["test('", "test(`", "test(\""];

/// The tests of `ui/tests/` named after a rule.
///
/// # Errors
///
/// Fails if a directory or a file cannot be read.
pub(super) fn find(root: &Path) -> Result<Vec<Test>, Failure> {
    let mut tests = Vec::new();
    let mut folders = vec![root.join("ui").join("tests")];
    while let Some(folder) = folders.pop() {
        if !folder.is_dir() {
            continue;
        }
        for path in workspace::sorted_entries(&folder)? {
            if path.is_dir() {
                folders.push(path);
            } else if SUFFIXES
                .iter()
                .any(|end| workspace::shown(&path).ends_with(end))
            {
                tests.extend(tests_in(&workspace::read(&path)?));
            }
        }
    }
    Ok(tests)
}

/// The tests of a source whose title starts with `mg_req_<4 digits>_<what>`.
fn tests_in(source: &str) -> Vec<Test> {
    CALLS
        .iter()
        .flat_map(|call| source.split(call).skip(1))
        .filter_map(|title| {
            let name = name(title);
            rule_number(&name).map(|number| Test { name, number })
        })
        .collect()
}

/// The name of the test in its title, which may go on with the case it runs, such as
/// `mg_req_1455_components_meet_aa dark es`.
fn name(title: &str) -> String {
    title
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}

/// Adds the outcomes of the last run of the check `ui`, when there was one.
///
/// # Errors
///
/// Fails if a report cannot be read.
pub(super) fn outcomes(
    root: &Path,
    outcomes: &mut BTreeMap<String, Outcome>,
) -> Result<(), Failure> {
    let reports = root.join("ui").join("reports");
    for (file, read) in [
        ("unit.json", units as fn(&Json, &mut BTreeMap<_, _>)),
        ("browser.json", browser),
    ] {
        let path = reports.join(file);
        if path.is_file() {
            read(&Json::parse(&workspace::read(&path)?)?, outcomes);
        }
    }
    Ok(())
}

/// The items of the list `key` of `json`.
fn list<'a>(json: &'a Json, key: &str) -> &'a [Json] {
    json.get(key).map(Json::items).unwrap_or_default()
}

/// Reads the report of Vitest.
fn units(report: &Json, outcomes: &mut BTreeMap<String, Outcome>) {
    for test in list(report, "testResults")
        .iter()
        .flat_map(|file| list(file, "assertionResults"))
    {
        record(test, test.get("status"), outcomes);
    }
}

/// Reads the report of Playwright, or one of its suites: a file, or a group in it.
fn browser(suite: &Json, outcomes: &mut BTreeMap<String, Outcome>) {
    for spec in list(suite, "specs") {
        // One for each browser.
        for run in list(spec, "tests") {
            record(spec, run.get("status"), outcomes);
        }
    }
    for inner in list(suite, "suites") {
        browser(inner, outcomes);
    }
}

/// Notes what became of `test`, whose `status` is a word of Vitest or of Playwright.
fn record(test: &Json, status: Option<&Json>, outcomes: &mut BTreeMap<String, Outcome>) {
    let title = test.get("title").and_then(Json::as_str).unwrap_or_default();
    if !title.starts_with(PREFIX) {
        return;
    }
    let outcome = match status.and_then(Json::as_str) {
        Some("passed" | "expected") => Outcome::Passed,
        Some("skipped" | "pending" | "todo" | "disabled") => Outcome::Ignored,
        // A test that passes only when it runs again is a failure too.
        _ => Outcome::Failed,
    };
    note(outcomes, name(title), outcome);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;

    use super::super::sources::{Outcome, Test};
    use super::{find, outcomes};
    use crate::support::scratch;

    fn named(tests: &[Test]) -> Vec<(&str, u16)> {
        tests
            .iter()
            .map(|test| (test.name.as_str(), test.number))
            .collect()
    }

    #[test]
    fn mg_req_0167_the_tests_of_the_interface_are_found() {
        let root = scratch("traceability-ui");
        assert!(find(&root).unwrap().is_empty());
        let tests = root.join("ui/tests/unit");
        fs::create_dir_all(&tests).unwrap();
        let source = "test('mg_req_1439_names', () => {});\n\
                      describe('mg_req_1480', () => {\n  test(`mg_req_1455_aa ${theme}`);\n\
                      test('another', f);";
        fs::write(tests.join("a.test.ts"), source).unwrap();
        fs::write(tests.join("page.ts"), "test('mg_req_1438_no', f)").unwrap();
        fs::write(root.join("ui/tests/b.spec.ts"), "test('mg_req_1481_b', f)").unwrap();
        assert_eq!(
            named(&find(&root).unwrap()),
            [
                ("mg_req_1481_b", 1481),
                ("mg_req_1439_names", 1439),
                ("mg_req_1455_aa", 1455)
            ]
        );
    }

    #[test]
    fn mg_req_0167_the_reports_of_the_interface_give_the_outcomes() {
        let root = scratch("traceability-ui-reports");
        let mut found = BTreeMap::new();
        outcomes(&root, &mut found).unwrap();
        assert!(found.is_empty());
        let reports = root.join("ui/reports");
        fs::create_dir_all(&reports).unwrap();
        let unit = r#"{"testResults": [{"assertionResults": [
            {"title": "mg_req_1439_names", "status": "passed"},
            {"title": "mg_req_1480_values", "status": "failed"},
            {"title": "another", "status": "failed"}]}]}"#;
        fs::write(reports.join("unit.json"), unit).unwrap();
        let browser = r#"{"suites": [{"specs": [
            {"title": "mg_req_1455_pictures light", "tests": [{"status": "skipped"}, {"status": "expected"}]},
            {"title": "mg_req_1455_aa light", "tests": [{"status": "expected"}]},
            {"title": "mg_req_1455_aa dark", "tests": [{"status": "unexpected"}]},
            {"title": "mg_req_1455_aa dark es", "tests": [{"status": "expected"}]}],
            "suites": [{"specs": [
            {"title": "mg_req_1481_a", "tests": [{"status": "flaky"}]},
            {"title": "mg_req_1481_b", "tests": [{"status": "skipped"}]}]}]}]}"#;
        fs::write(reports.join("browser.json"), browser).unwrap();
        outcomes(&root, &mut found).unwrap();
        let expected = [
            ("mg_req_1439_names", Outcome::Passed),
            ("mg_req_1455_aa", Outcome::Failed),
            ("mg_req_1455_pictures", Outcome::Passed),
            ("mg_req_1480_values", Outcome::Failed),
            ("mg_req_1481_a", Outcome::Failed),
            ("mg_req_1481_b", Outcome::Ignored),
        ];
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            expected.map(|(name, outcome)| (name.to_owned(), outcome))
        );
    }
}
