//! The rows and the errors that `mergus dev` shows (MG-REQ-1308).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealDatabase;

use super::super::publish::run_on;
use super::super::{ROOT, worked};
use super::{Step, dev_showing, everything, two_models};

/// MG-REQ-1308: a saved model shows its rows as `mergus preview` does, what the engine rejects
/// is shown like an error of the project, and nothing is published nor left in scratch.
#[test]
fn mg_req_1308_a_saved_model_shows_its_rows() {
    let files = two_models();
    let reads = "pauta: 1\nname: intermediate.orders\ninputs: {slow: intermediate.slow}\n\
                 code: {duckdb: orders.sql}\ncolumns: {id: int32}\n";
    for (path, text) in [("model.yaml", reads), ("sql", "SELECT id FROM slow")] {
        let path = Path::new(ROOT).join(format!("code/models/orders.{path}"));
        files.write(&path, text.as_bytes()).unwrap();
    }
    let (stdout, stderr) = dev_showing(
        &files,
        &[],
        &[
            Step::Save("code/models/orders.sql", "SELECT 10 AS id FROM slow"),
            Step::Save(
                "code/models/orders.sql",
                "SELECT CAST('ten' AS INTEGER) AS id FROM slow",
            ),
            Step::Save("code/models/orders.sql", "SELECT id + 5 AS id FROM slow"),
            Step::Interrupt,
        ],
    );
    let shown = stdout.matches("model `intermediate.orders`, step `intermediate.orders`: 1 row(s)");
    assert_eq!(shown.count(), 2, "{stdout}{stderr}");
    assert!(stdout.contains("\n10\n"), "{stdout}");
    assert!(stdout.contains("\n7\n"), "{stdout}");
    assert_eq!(stderr.matches("error[MG-0708]").count(), 1, "{stderr}");
    let mut left = Vec::new();
    everything(&files, Path::new(ROOT), &mut left);
    let made = left.iter().map(|(name, _)| name.as_str());
    let made: Vec<&str> = made
        .filter(|name| name.contains("mergus") && !name.ends_with("mergus.toml"))
        .collect();
    let previews = &worked("previews/");
    let version = &format!("{ROOT}/mergus/published/catalog/state_version");
    assert!(
        made.iter()
            .all(|name| name.starts_with(previews) || *name == version),
        "{made:?}"
    );
}

/// MG-REQ-0604.3: a saved model whose result has another type than its declaration is refused
/// with the message `validate` gives, before any preview, and one that says its cast works.
#[test]
fn mg_req_0604_3_dev_refuses_the_types_validate_refuses() {
    const DAY: &str = "SELECT INTERVAL 1 DAY AS id";
    let files = two_models();
    let zoned = "SELECT CAST(epoch(date_trunc('day', TIMESTAMPTZ '2026-07-01 23:30:00+00') \
                 AT TIME ZONE 'Asia/Tokyo') AS INTEGER) AS id";
    let (stdout, stderr) = dev_showing(
        &files,
        &[],
        &[
            Step::Save("code/models/orders.sql", DAY),
            Step::Save("code/models/orders.sql", "SELECT len(['a']) AS id"),
            Step::Save(
                "code/models/orders.sql",
                "SELECT CAST(len(['a']) AS INTEGER) AS id",
            ),
            Step::Save("code/models/orders.sql", zoned),
            Step::Interrupt,
        ],
    );
    assert_eq!(stderr.matches("error[MG-0661]").count(), 2, "{stderr}");
    // It passes at the start and after the two last ones.
    assert_eq!(stdout.matches(": no errors").count(), 3, "{stdout}");
    assert!(stdout.contains("\n1\n"), "{stdout}");
    assert!(stdout.contains("\n1782896400\n"), "{stdout}");
    let files = two_models();
    let orders = Path::new(ROOT).join("code/models/orders.sql");
    files.write(&orders, DAY.as_bytes()).unwrap();
    let database = RealDatabase::new(Path::new(""));
    let validated = run_on(&files, &database, 7, &["validate"]);
    assert_eq!(validated.exit, 1, "{validated:?}");
    let told = &validated.stderr;
    assert!(told.starts_with("error[MG-0661]"), "{told}");
    assert!(told.contains("\n  --> code/models/orders.sql"), "{told}");
    assert!(stderr.starts_with(told.as_str()), "{stderr}\n{told}");
}
