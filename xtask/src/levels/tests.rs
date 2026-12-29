//! Tests of the checks of the test levels.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{document, fuzz_targets, nightly, property_tests, scan, test_levels};
use crate::failure::Failure;
use crate::support::scratch;
use crate::workspace;

const LEVELS: &str = r#"
[slt]
file = "tests/all.rs"
test = "slt"

[[parser]]
function = "mergus_demo::Name::parse"
file = "tests/all.rs"
test = "names"
"#;

/// Its `IGNORE` stands for the start of the attribute that ignores a test, [`scan::IGNORE`].
const TESTS: &str = r#"
#[test]
fn slt() {
    run();
}

#[test]
fn plans() {
    insta::assert_snapshot!("plan", shown());
}

#[test]
fn replays() {
    replay("words");
}

#[test]
IGNORE]
fn ignored() {
    insta::assert_snapshot!("plan", shown());
}

proptest! {
    /// Names.
    #[test]
    fn names(name in names()) {
        Name::parse(&name);
    }
}
"#;

const SOURCE: &str = r"
impl Name {
    /// Parses.
    pub fn parse(text: &str) -> Option<Self> {
        None
    }

    pub(crate) fn parse_private(text: &str) {}
}

impl<'a> From<&'a str> for Other<'a> {
    pub fn read_files(
        files: &dyn FileSystem,
    ) -> bool {
        true
    }
}
";

/// Writes `text` as the file `path` under `root`.
fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A repository that passes the checks but for the outputs and the inputs, whose entries
/// `more` gives.
fn repository(name: &str, more: &str) -> PathBuf {
    let root = scratch(name);
    write(&root, "tests/levels.toml", &format!("{LEVELS}{more}"));
    write(
        &root,
        "tests/all.rs",
        &TESTS.replace("IGNORE", scan::IGNORE),
    );
    write(
        &root,
        "tests/snapshots/all__plan.snap",
        "---\nsource: x\n---\n{}\n",
    );
    write(
        &root,
        "tests/slt/shop/shop.slt",
        "\nquery I\nSELECT 1\n----\n1\n",
    );
    write(
        &root,
        "tests/slt/shop/code/project.toml",
        "name = \"shop\"\n",
    );
    write(&root, "crates/mergus-demo/Cargo.toml", "");
    write(&root, "crates/mergus-demo/src/lib.rs", SOURCE);
    write(&root, "fuzz/Cargo.toml", "[[bin]]\nname = \"words\"\n");
    write(&root, "fuzz/corpus/words/one", "a");
    root
}

/// The findings of `check`, as one text.
fn findings(result: Result<(), Failure>) -> String {
    result.map_or_else(|failure| format!("{failure:?}"), |()| String::new())
}

#[test]
fn mg_req_0105_every_output_has_a_snapshot() {
    let entry = |output: &str, test: &str| {
        format!(
            "\n[[snapshot]]\noutput = \"{output}\"\nfile = \"tests/all.rs\"\ntest = \"{test}\"\n"
        )
    };
    let all: String = super::OUTPUTS
        .iter()
        .map(|output| entry(output, "plans"))
        .collect();
    let root = repository("levels-snapshots", &all);
    assert_eq!(findings(test_levels(&root)), "");

    write(
        &root,
        "tests/snapshots/all__plan.snap",
        "---\nsource: x\n---\n",
    );
    assert!(findings(test_levels(&root)).contains("snapshot `plan` of `plan` is not committed"));
    write(&root, "tests/slt/empty/empty.slt", "# nothing\n");
    write(&root, "tests/slt/quiet/quiet.slt", "# nothing\n");
    write(&root, "tests/slt/quiet/code/project.toml", "name = \"a\"\n");
    write(&root, "tests/slt/bare/bare.slt", "\nquery I\nSELECT 1\n");
    let found = findings(test_levels(&root));
    for case in ["empty", "quiet", "bare"] {
        let expected = format!("tests/slt/{case} is not a project");
        assert!(found.contains(&expected), "{expected}\n{found}");
    }

    let some = entry("plan", "ignored") + &entry("events", "slt") + &entry("other", "absent");
    let found = findings(test_levels(&repository("levels-missing", &some)));
    for expected in [
        "has no [[snapshot]] `manifest`",
        "has an unknown [[snapshot]] `other`",
        "`ignored` is not a test of tests/all.rs that runs",
        "`absent` is not a test of tests/all.rs that runs",
        "`slt` compares no `insta` snapshot of `events`",
    ] {
        assert!(found.contains(expected), "{expected}\n{found}");
    }
}

#[test]
fn mg_req_0157_every_parser_has_a_round_trip_test() {
    let root = repository("levels-parsers", "");
    assert_eq!(findings(property_tests(&root)), "");

    let source = format!("{SOURCE}\npub fn parse_day(text: &str) -> Option<u8> {{\n    None\n}}\n");
    write(&root, "crates/mergus-demo/src/lib.rs", &source);
    let found = findings(property_tests(&root));
    assert!(
        found.contains("`mergus_demo::parse_day` is not in"),
        "{found}"
    );

    write(&root, "crates/mergus-demo/src/lib.rs", "");
    let found = findings(property_tests(&root));
    assert!(found.contains("is not a function of its crate"), "{found}");

    write(&root, "crates/mergus-demo/src/lib.rs", SOURCE);
    let fixed = TESTS.replace("    /// Names.", "    #![proptest_config(cases(8))]");
    write(&root, "tests/all.rs", &fixed);
    let found = findings(property_tests(&root));
    assert!(found.contains("sets its own number of cases"), "{found}");
    write(
        &root,
        "tests/all.rs",
        &TESTS.replace("proptest! {", "mod plain {"),
    );
    let found = findings(property_tests(&root));
    assert!(found.contains("is not in a `proptest!` block"), "{found}");
    write(
        &root,
        "tests/all.rs",
        &TESTS.replace("Name::parse(&name)", "drop(name)"),
    );
    let found = findings(property_tests(&root));
    assert!(
        found.contains("does not call `mergus_demo::Name::parse`"),
        "{found}"
    );
}

#[test]
fn mg_req_0157_public_parsing_functions_are_found() {
    let names: Vec<String> = scan::public_functions(SOURCE)
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(names, ["Name::parse", "Other::read_files"]);
    let found = scan::parsing_functions(&workspace::root().unwrap()).unwrap();
    for function in [
        "mergus_contracts::read",
        "mergus_contracts::Schema::parse",
        "mergus_project::toml_to_json",
        "mergus_project::read_sql_steps",
        "mergus_menura::read_output",
        "mergus_catalog::LogicalType::to_json",
    ] {
        assert!(found.contains(function), "{function}: {found:?}");
    }
}

#[test]
fn mg_req_0158_every_input_has_a_fuzz_target() {
    let target = |name: &str| {
        format!(
            "\n[[input]]\nname = \"{name}\"\ntarget = \"words\"\nfile = \"tests/all.rs\"\n\
             test = \"replays\"\n"
        )
    };
    let all: String = super::INPUTS.iter().map(|input| target(input)).collect();
    let root = repository("levels-inputs", &all);
    assert_eq!(findings(fuzz_targets(&root)), "");

    write(&root, "fuzz/Cargo.toml", "[[bin]]\nname = \"other\"\n");
    fs::remove_file(root.join("fuzz/corpus/words/one")).unwrap();
    let found = findings(fuzz_targets(&root));
    for expected in [
        "names the target `words`, which fuzz/Cargo.toml does not have",
        "fuzz/corpus/words/ has no versioned input",
        "no input of tests/levels.toml names the fuzz target `other`",
    ] {
        assert!(found.contains(expected), "{expected}\n{found}");
    }

    let absent = "\n[[input]]\nname = \"json-mcp\"\nabsent = \"none\"\nuntil_crate = \"demo\"\n\
                  \n[[input]]\nname = \"json-stdin\"\nabsent = \"\"\nuntil_code = \"Option<Self>\"\n";
    let found = findings(fuzz_targets(&repository("levels-absent", absent)));
    for expected in [
        "has no [[input]] `selectors`",
        "`json-mcp` is declared absent, but `mergus-demo` reads it",
        "`json-stdin` is declared absent, but `mergus-demo` reads it",
        "`json-stdin` has neither a target nor the reason it is absent",
    ] {
        assert!(found.contains(expected), "{expected}\n{found}");
    }
}

/// The nightly workflow of this repository and its fuzz targets.
fn workflow() -> (String, BTreeSet<String>) {
    let root = workspace::root().unwrap();
    let path = root.join(".github").join("workflows").join("nightly.yml");
    let targets = document::fuzz_bins(&root).unwrap();
    (workspace::read(&path).unwrap(), targets)
}

#[test]
fn mg_req_0107_nightly_workflow() {
    let (text, targets) = workflow();
    assert_eq!(nightly::problems(&text, &targets), Vec::<String>::new());
    for (part, without, expected) in [
        (
            "cron: \"17 3 * * *\"",
            "cron: \"17 3 * * 1\"",
            "fires every day",
        ),
        (
            "cargo mutants --workspace",
            "cargo mutants",
            "the full mutation set",
        ),
        ("shard: [0, 1, ", "shard: [1, ", "run the 127 shards"),
        ("selectors, ", "", "fuzz target `selectors`"),
        ("total_time=600", "total_time=60", "600 seconds"),
        ("-- differential::", "", "every differential pair"),
        ("-- containers::", "", "with containers"),
        (
            "MERGUS_E2E_POSTGRES: ",
            "OTHER: ",
            "the database of those tests",
        ),
        (
            "PROPTEST_CASES: 10000",
            "PROPTEST_CASES: 1000",
            "10000 cases",
        ),
        ("--tests -- mg_req_0157", "--tests", "every property test"),
        ("--seeds 5000", "--seeds 500", "simulates 10000 seeds"),
        ("\"18\", \"19\"", "\"18\", \"18\"", "simulates 95000 seeds"),
        (
            "    timeout-minutes: 120",
            "    continue-on-error: true",
            "lets a job fail",
        ),
    ] {
        assert!(text.contains(part), "{part}");
        let found = nightly::problems(&text.replace(part, without), &targets).join("\n");
        assert!(found.contains(expected), "{expected}\n{found}");
    }
}

#[test]
fn mg_req_0108_mg_req_0159_the_night_builds_twice_and_scores_the_mutants() {
    let (text, targets) = workflow();
    for (part, without, expected) in [
        (
            "--shards 128",
            "--shards 127",
            "the score of the 128 shards",
        ),
        (
            "cargo xtask reproducible-build",
            "true",
            "the reproducible build",
        ),
    ] {
        assert!(text.contains(part), "{part}");
        let found = nightly::problems(&text.replace(part, without), &targets).join("\n");
        assert!(found.contains(expected), "{expected}\n{found}");
    }
}

/// The check reads every workflow, and finds the line that kept the night of #877 from running.
#[test]
fn mg_req_0107_a_workflow_that_is_not_yaml_fails() {
    let root = scratch("levels-workflows");
    let source = workspace::root().unwrap();
    let nightly_file = root.join(".github").join("workflows").join("nightly.yml");
    let other = nightly_file.with_file_name("other.yml");
    fs::create_dir_all(nightly_file.parent().unwrap()).unwrap();
    fs::create_dir_all(root.join("fuzz")).unwrap();
    let manifest = source.join("fuzz").join("Cargo.toml");
    fs::copy(manifest, root.join("fuzz").join("Cargo.toml")).unwrap();
    let block = "run: |\n          cargo test --locked --package mergus-sim";
    let (text, _) = workflow();
    assert!(text.contains(block));
    fs::write(&nightly_file, &text).unwrap();
    assert_eq!(findings(nightly(&root)), "");
    let plain = text.replace(block, "run: cargo test --locked --package mergus-sim");
    fs::write(&nightly_file, plain).unwrap();
    assert!(findings(nightly(&root)).contains("-- differential::`"));
    fs::write(&nightly_file, &text).unwrap();
    fs::write(&other, "name: a: b\n").unwrap();
    assert!(findings(nightly(&root)).contains("other.yml:1 is not YAML"));
}

/// This repository passes the four checks.
#[test]
fn mg_req_0105_levels_of_this_repository() {
    let root = workspace::root().unwrap();
    for check in [test_levels, property_tests, fuzz_targets, super::nightly] {
        assert_eq!(findings(check(&root)), "");
    }
}
