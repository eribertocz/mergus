//! The deprecated forms of a project (MG-REQ-1554): their warnings, and their rewriting, once
//! and with nothing left to do after.

use std::fmt::Write as _;
use std::path::Path;

use mergus_ports::real::RealSqlParser;
use mergus_sim::SimFileSystem;
use mergus_upkeep::{deprecated, references, rewrite};

use crate::support::{ROOT, project, text};

/// The files of the project, with every deprecated form.
const FILES: [(&str, &str); 6] = [
    (
        "project.toml",
        "name = \"shop\"\n[notify]\nurl = 'secret:hook'\n",
    ),
    (
        "sources/crm.toml",
        "# connection = \"secret:crm\"\nkind = \"database\"\nengine = \"postgresql\"\n\
         connection = \"secret:crm\"\nwindow = \"22:00-06:00\"\n[tables.orders]\nkey = \"id\"\n\
         incremental = \"at\"\noverlap = '90m' # late rows\ndeletes = \"column:gone\"\n",
    ),
    (
        "sources/till.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"till\" }\n",
    ),
    ("sources/notes.md", "connection = \"secret:notes\"\n"),
    (
        "models/gold/trade/mergus.toml",
        "[days]\npartition_by = \"day:month\" # by month\nchecks = [\"unique(day)\", \"nonsense(\"]\n",
    ),
    (
        "models/mergus.toml",
        "[orders]\nchecks = [\n  \"not_null(id)\", # the key\n  \"warn expr('id > 1')\",\n]\n\
         [others]\nchecks = []\n[all]\n\
         checks = [\"freshness(id, max=1d)\", \"freshness(id, max=2d)\"]\n",
    ),
];

/// The project of [`FILES`].
fn old() -> SimFileSystem {
    let files = project(&FILES);
    for model in ["orders", "others", "gold/trade/days"] {
        crate::support::write(&files, &format!("models/{model}.sql"), "SELECT 1 AS id\n");
    }
    files
}

/// The texts of [`FILES`] in `files`, each after its path.
fn texts(files: &SimFileSystem) -> String {
    let mut all = String::new();
    for (path, _) in FILES {
        writeln!(all, "--- {path}\n{}", text(files, path).unwrap()).unwrap();
    }
    all
}

#[test]
fn mg_req_1554_every_deprecated_form_is_warned_and_rewritten_once() {
    let (files, parser, root) = (old(), RealSqlParser::new(), Path::new(ROOT));
    let mut story = String::new();
    writeln!(story, "{:#?}", references(&files, root).unwrap()).unwrap();
    for warning in deprecated(&files, &parser, root) {
        writeln!(story, "{warning:?}").unwrap();
    }
    let before = texts(&files);
    let dry = rewrite(&files, &parser, root, true).unwrap();
    assert_eq!(texts(&files), before, "a dry run writes nothing");
    let done = rewrite(&files, &parser, root, false).unwrap();
    assert_eq!(dry, done);
    writeln!(story, "{done:#?}\n{}", texts(&files)).unwrap();
    insta::with_settings!({prepend_module_to_snapshot => false, omit_expression => true}, {
        insta::assert_snapshot!("forms", story);
    });

    let after = texts(&files);
    let again = rewrite(&files, &parser, root, false).unwrap();
    assert!(again.changed.is_empty(), "{again:?}");
    assert_eq!(again.left.len(), done.left.len());
    assert_eq!(texts(&files), after);
}

#[test]
fn mg_req_1554_a_project_that_cannot_be_read_or_written_is_refused() {
    let (parser, root) = (RealSqlParser::new(), Path::new(ROOT));
    let nothing = SimFileSystem::new();
    let error = rewrite(&nothing, &parser, root, false).unwrap_err();
    assert_eq!(error.code(), "MG-1303");
    assert_eq!(references(&nothing, root).unwrap_err(), error);
    assert!(deprecated(&nothing, &parser, root).is_empty());
}

/// A list is moved beside a table of warnings unless it has warnings of its own.
#[test]
fn mg_req_1554_a_table_of_warnings_that_exists_is_not_written_over() {
    let left = |entry: &str| {
        let models =
            format!("[orders]\nchecks = [\"{entry}\"]\n[orders.warnings]\nnot_null = \"id\"\n");
        let files = project(&[
            ("project.toml", "name = \"shop\"\n"),
            ("models/mergus.toml", &models),
            ("models/orders.sql", "SELECT 1 AS id\n"),
        ]);
        let done = rewrite(&files, &RealSqlParser::new(), Path::new(ROOT), false).unwrap();
        let left: Vec<String> = done
            .left
            .iter()
            .map(|left| left.message.to_string())
            .collect();
        (done.changed.len(), left.concat())
    };
    assert_eq!(left("unique(id)"), (1, String::new()));
    let (changed, reason) = left("warn unique(id)");
    assert_eq!(changed, 0);
    let said = "`orders.warnings` is a table already";
    assert!(reason.contains(said), "{reason}");
}
