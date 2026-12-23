//! The rows `mergus dev` shows (MG-REQ-1308) and the parameters given to it (MG-REQ-0697).

use std::path::Path;
use std::sync::atomic::AtomicBool;

use mergus_ports::real::RealDatabase;

use super::super::publish::run_on;
use super::super::{PROJECT, ROOT, project};
use super::{Step, dev_showing, everything, two_models};
use crate::args::Invocation;
use crate::preview::LastStep;

/// `mergus dev` with `args`.
pub(super) fn invocation(args: &[&str]) -> Invocation {
    let line = [&["dev"], args].concat();
    let line: Vec<String> = line.into_iter().map(str::to_owned).collect();
    crate::args::parse(&line).unwrap()
}

/// MG-REQ-1308: a saved model shows its rows as `mergus preview` does, what the engine rejects
/// is shown like an error of the project, and nothing is published nor left in scratch.
#[test]
fn mg_req_1308_a_saved_model_shows_its_rows() {
    let files = two_models();
    let (stdout, stderr) = dev_showing(
        &files,
        &[
            Step::Save("models/orders.sql", "SELECT 10 AS id"),
            Step::Save("models/orders.sql", "SELECT CAST('ten' AS INTEGER) AS id"),
            Step::Save("models/orders.sql", "SELECT id + 5 AS id FROM slow"),
            Step::Interrupt,
        ],
        &LastStep::new(&invocation(&[])),
        &AtomicBool::new(false),
    );
    let shown = stdout.matches("model `orders`, step `_step1`: 1 row(s)");
    assert_eq!(shown.count(), 2, "{stdout}{stderr}");
    assert!(stdout.contains("\n10\n"), "{stdout}");
    assert!(stdout.contains("\n7\n"), "{stdout}");
    assert_eq!(stderr.matches("error[MG-0708]").count(), 1, "{stderr}");
    let mut left = Vec::new();
    everything(&files, Path::new(ROOT), &mut left);
    let made = left.iter().map(|(name, _)| name.as_str());
    let made: Vec<&str> = made.filter(|name| name.contains(".mergus")).collect();
    let previews = "/work/sales/.mergus/work/previews/";
    assert!(
        made.iter().all(|name| name.starts_with(previews)),
        "{made:?}"
    );
}

/// MG-REQ-0604.3, MG-REQ-0605: a saved model whose result has a type no run carries is refused
/// with the message `validate` gives, before any preview, and a time zone works.
#[test]
fn mg_req_0604_3_dev_refuses_the_types_validate_refuses() {
    const LIST: &str = "SELECT ['a'] AS tags";
    let files = two_models();
    let zoned = "SELECT date_trunc('day', TIMESTAMPTZ '2026-07-01 23:30:00+00') \
                 AT TIME ZONE 'Asia/Tokyo' AS moment";
    let (stdout, stderr) = dev_showing(
        &files,
        &[
            Step::Save("models/orders.sql", LIST),
            Step::Save("models/orders.sql", "SELECT to_json(['a']) AS tags"),
            Step::Save("models/orders.sql", zoned),
            Step::Interrupt,
        ],
        &LastStep::new(&invocation(&[])),
        &AtomicBool::new(false),
    );
    assert_eq!(stderr.matches("error[").count(), 1, "{stderr}");
    // The check itself refuses the list: it passes at the start and after the two others.
    assert_eq!(stdout.matches(": no errors").count(), 3, "{stdout}");
    assert!(stdout.contains("[\"a\"]"), "{stdout}");
    assert!(stdout.contains("2026-07-01 09:00:00"), "{stdout}");
    let files = project(&[
        ("project.toml", PROJECT),
        ("models/orders.sql", LIST),
        ("models/slow.sql", "SELECT 2 AS id"),
    ]);
    let database = RealDatabase::new(Path::new(""));
    let validated = run_on(&files, &database, 7, &["validate"]);
    assert_eq!(validated.exit, 1, "{validated:?}");
    assert!(
        validated.stderr.starts_with("error[MG-0657]"),
        "{validated:?}"
    );
    let file = "\n  --> models/orders.sql\n";
    assert!(validated.stderr.contains(file), "{validated:?}");
    assert_eq!(stderr, validated.stderr);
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
