//! The parameters given to `mergus dev` (MG-REQ-0697).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealDatabase;

use super::super::publish::run_on;
use super::super::{ROOT, project};
use super::{Step, dev_showing, two_models};

/// MG-REQ-0697: `dev` computes with the value of `--param`, also after `project.toml` gives the
/// parameter another one, and says when that value no longer fits.
#[test]
fn mg_req_0697_dev_computes_with_another_value() {
    let files = two_models();
    let toml = "name = \"sales\"\n[parameters]\nmin_id = 2\n";
    files
        .write(&Path::new(ROOT).join("project.toml"), toml.as_bytes())
        .unwrap();
    let (stdout, stderr) = dev_showing(
        &files,
        &["--param", "min_id=30"],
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
