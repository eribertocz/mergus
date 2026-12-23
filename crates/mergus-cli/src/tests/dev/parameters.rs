//! The parameters given to `mergus dev` (MG-REQ-0697).

use std::path::Path;
use std::sync::atomic::AtomicBool;

use mergus_ports::real::RealDatabase;

use super::super::project;
use super::super::publish::run_on;
use super::{LastStep, Step, dev_showing, two_models};
use crate::args::Invocation;

/// `mergus dev` with `args`.
pub(super) fn invocation(args: &[&str]) -> Invocation {
    let line = [&["dev"], args].concat();
    let line: Vec<String> = line.into_iter().map(str::to_owned).collect();
    crate::args::parse(&line).unwrap()
}

/// MG-REQ-0697: `dev` computes with the value of `--param`, also after `project.toml` gives the
/// parameter another one, and says when that value no longer fits.
#[test]
fn mg_req_0697_dev_computes_with_another_value() {
    let files = two_models();
    let asked = invocation(&["--param", "min_id=30"]);
    let (stdout, stderr) = dev_showing(
        &files,
        &[
            Step::Save(
                "project.toml",
                "name = \"sales\"\n[parameters]\nmin_id = 1\n",
            ),
            Step::Save("models/orders.sql", "SELECT $min_id AS id"),
            Step::Save(
                "project.toml",
                "name = \"sales\"\n[parameters]\nmin_id = \"a\"\n",
            ),
            Step::Save("models/orders.sql", "SELECT $min_id AS other"),
            Step::Interrupt,
        ],
        &LastStep::new(&asked),
        &AtomicBool::new(false),
    );
    assert_eq!(stdout.matches("\n30\n").count(), 1, "{stdout}{stderr}");
    assert!(stdout.contains("--param"), "{stdout}");
    assert_eq!(stderr.matches("error[MG-").count(), 1, "{stderr}");
    assert!(stderr.contains("min_id"), "{stderr}");
}

/// MG-REQ-0697.1: `dev` ends at its start when a parameter given is wrong.
#[test]
fn mg_req_0697_1_dev_refuses_a_wrong_parameter() {
    let toml = "name = \"sales\"\n[parameters]\nmin_id = 1\n";
    let files = project(&[
        ("project.toml", toml),
        ("models/orders.sql", "SELECT 1 AS id"),
    ]);
    for (given, code) in [
        ("min_id", "MG-1301"),
        ("other=1", "MG-06"),
        ("min_id=\"a\"", "MG-06"),
    ] {
        let database = RealDatabase::new(Path::new(""));
        let outcome = run_on(&files, &database, 7, &["dev", "--param", given]);
        assert_eq!(outcome.exit, 1, "{given}: {outcome:?}");
        assert!(
            outcome.stderr.contains(&format!("error[{code}")),
            "{outcome:?}"
        );
    }
}
