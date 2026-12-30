//! MG-REQ-0321, MG-REQ-1301 and MG-REQ-1349: `mergus init`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;

use super::{Outcome, PROJECT, ROOT, exists, mergus, mergus_in, project, text};

/// The `code/project.toml` of the defaults in [`ROOT`].
const DEFAULT_PROJECT: &str = "#:schema https://mergus.dev/schemas/project.schema.json\n\
                               name = \"sales\"\n\
                               \n\
                               [warehouse]\n\
                               encrypted = false\n";

/// The three next steps, in order.
const NEXT: [&str; 3] = [
    "mergus new model first_model",
    "mergus validate",
    "mergus plan",
];

/// The lines of `out` that are next steps, in order.
fn next_steps(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|line| NEXT.contains(line))
        .map(str::to_owned)
        .collect()
}

/// The number of questions asked on standard error.
fn questions(outcome: &Outcome) -> usize {
    outcome.stderr.matches("]: ").count()
}

#[test]
fn mg_req_0321_schema_line_written() {
    let files = project(&[]);
    assert_eq!(mergus(&files, &["init"]).exit, 0);
    let written = text(&files, "code/project.toml").unwrap();
    assert_eq!(
        written.lines().next(),
        Some("#:schema https://mergus.dev/schemas/project.schema.json")
    );
    assert_eq!(mergus(&files, &["add", "source", "crm"]).exit, 0);
    let source = text(&files, "code/sources/crm.toml").unwrap();
    assert_eq!(
        source.lines().next(),
        Some("#:schema https://mergus.dev/schemas/source.schema.json")
    );
}

/// MG-REQ-1301 and MG-REQ-0538.5: the questions say where the parts of the project are, and what is
/// answered as it is by default is not written.
#[test]
fn mg_req_1301_init_questions_and_three_next_steps() {
    let files = project(&[]);
    let outcome = mergus_in(&files, ROOT, &["init"], Some("shop\n\n/mnt/lake\n\n"));
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(questions(&outcome), 4, "{}", outcome.stderr);
    // Data outside the project folder is proposed encrypted (MG-REQ-0543.1).
    for default in ["[sales]", "[sqlite]", "[warehouse/data]", "[true]"] {
        assert!(outcome.stderr.contains(default), "{}", outcome.stderr);
    }
    assert_eq!(next_steps(&outcome.stdout), NEXT);
    let written = text(&files, "code/project.toml").unwrap();
    assert!(written.contains("name = \"shop\"\n"), "{written}");
    let store = "[warehouse]\ndata = \"/mnt/lake\"\nencrypted = true\n";
    assert!(written.contains(store), "{written}");
    let validated = mergus(&files, &["validate"]);
    assert_eq!(validated.exit, 0, "a valid project: {validated:?}");
}

#[test]
fn mg_req_1349_init_defaults_files_and_next_steps() {
    init_defaults_files_and_next_steps_1();
    init_defaults_files_and_next_steps_1_refused();
    init_defaults_files_and_next_steps_2();
    init_defaults_files_and_next_steps_3();
}

/// MG-REQ-1349.1: the defaults, the options that answer the questions, `--yes`.
fn init_defaults_files_and_next_steps_1() {
    let files = SimFileSystem::new();
    let folder = "/work/My Sales-2";
    files.create_dir_all(Path::new(folder)).unwrap();
    let outcome = mergus_in(&files, folder, &["init"], None);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(questions(&outcome), 0, "no terminal: no question");
    let written = String::from_utf8(
        files
            .read(&Path::new(folder).join("code/project.toml"))
            .unwrap(),
    );
    assert!(written.unwrap().contains("name = \"my_sales_2\"\n"));

    let files = project(&[]);
    let answered = mergus_in(&files, ROOT, &["init", "--yes"], Some("ignored\n"));
    assert_eq!(
        (answered.exit, questions(&answered)),
        (0, 0),
        "{answered:?}"
    );
    assert_eq!(text(&files, "code/project.toml").unwrap(), DEFAULT_PROJECT);

    let files = project(&[]);
    let args = ["init", "--name", "shop", "--data=lake", "--encrypted=false"];
    let partly = mergus_in(&files, ROOT, &args, Some("\n"));
    assert_eq!((partly.exit, questions(&partly)), (0, 1), "{partly:?}");
    assert!(partly.stderr.contains("[sqlite]"), "the catalog is asked");
    let written = text(&files, "code/project.toml").unwrap();
    assert!(written.contains("name = \"shop\"\n") && written.contains("data = \"lake\"\n"));

    let files = project(&[]);
    let options = [
        "init",
        "--yes",
        "--catalog-secret",
        "warehouse",
        "--data",
        "a\"b",
        "--files",
        "/srv/files",
    ];
    assert_eq!(mergus_in(&files, ROOT, &options, Some("")).exit, 0);
    let written = text(&files, "code/project.toml").unwrap();
    let store = "[warehouse]\ncatalog = { secret = \"warehouse\" }\ndata = \"a\\\"b\"\n\
                 encrypted = true\n\n[files]\nlocation = \"/srv/files\"\n";
    assert!(written.contains(store), "{written}");
}

/// MG-REQ-1349.1: an answer that is not allowed writes nothing.
fn init_defaults_files_and_next_steps_1_refused() {
    let files = project(&[]);
    let wrong = mergus(&files, &["init", "--encrypted", "maybe", "--json"]);
    assert_eq!(wrong.exit, 1);
    assert_eq!(wrong.of("diagnostic")[0]["code"], "MG-1301");
    assert!(!exists(&files, "code/project.toml"));

    let files = project(&[]);
    let invalid = mergus(&files, &["init", "--name", "Sales", "--json"]);
    assert_eq!(invalid.exit, 1);
    assert_eq!(invalid.of("diagnostic")[0]["code"], "MG-1305");
    assert!(!exists(&files, "code/project.toml"));
}

/// MG-REQ-1002: a connection typed where the name of its secret is asked is not repeated.
#[test]
fn mg_req_1002_a_connection_is_no_name_of_a_secret() {
    let connection = "host=db user=ana password=hunter2";
    let typed = format!("shop\n{connection}\n");
    let secret = ["--catalog-secret", connection];
    let to = ["catalog", "move", "--to", "postgres"];
    let there = project(&[("code/project.toml", PROJECT)]);
    let new = project(&[]);
    for outcome in [
        mergus_in(&new, ROOT, &["init"], Some(&typed)),
        mergus(&new, &[&["init"][..], &secret].concat()),
        mergus(&new, &[&["init", "--json"][..], &secret].concat()),
        mergus(&there, &[&to[..], &secret].concat()),
        mergus(&there, &[&to[..], &["--json"], &secret].concat()),
    ] {
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        let shown = [outcome.stdout.as_str(), outcome.stderr.as_str()].concat();
        assert!(shown.contains("MG-1301"), "{shown}");
        assert!(shown.contains("mergus secret set"), "{shown}");
        for secret in ["hunter2", "ana"] {
            assert!(!shown.contains(secret), "{shown}");
        }
    }
}

/// MG-REQ-1349.2: the files written, and a folder that already has a project.
fn init_defaults_files_and_next_steps_2() {
    let files = project(&[]);
    assert_eq!(mergus(&files, &["init"]).exit, 0);
    assert_eq!(text(&files, "code/project.toml").unwrap(), DEFAULT_PROJECT);
    // MG-REQ-0538.6: `code/` is the repository, and holds nothing to ignore.
    assert!(!exists(&files, ".gitignore") && !exists(&files, "code/.gitignore"));
    for folder in ["code/models", "code/sources"] {
        assert!(exists(&files, folder), "{folder}");
        assert!(
            files
                .list_dir(&Path::new(ROOT).join(folder))
                .unwrap()
                .is_empty()
        );
    }

    let taken = project(&[("code/project.toml", PROJECT)]);
    let outcome = mergus(&taken, &["init", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert_eq!(outcome.of("diagnostic")[0]["code"], "MG-1307");
    assert_eq!(text(&taken, "code/project.toml").unwrap(), PROJECT);
    assert!(!exists(&taken, "code/models"));
    let human = mergus(&taken, &["init"]);
    assert_eq!(human.exit, 1);
    assert!(
        human.stderr.starts_with("error[MG-1307]"),
        "{}",
        human.stderr
    );
}

/// MG-REQ-1349.3: the next steps, last and in order; with `--json` they are for no person,
/// and not written (MG-REQ-1128.4).
fn init_defaults_files_and_next_steps_3() {
    let outcome = mergus(&project(&[]), &["init"]);
    assert_eq!(next_steps(&outcome.stdout), NEXT);
    let last: Vec<&str> = outcome.stdout.lines().rev().take(3).collect();
    let mut last: Vec<&str> = last.into_iter().map(str::trim).collect();
    last.reverse();
    assert_eq!(last, NEXT);

    let json = mergus(&project(&[]), &["init", "--json"]);
    assert_eq!(json.exit, 0);
    assert_eq!(json.of("run_started")[0]["command"], "init");
    assert_eq!(json.of("run_finished")[0]["exit_code"], 0);
    assert_eq!(next_steps(&json.stdout), [""; 0]);
    assert_eq!(json.stderr, "");
}

/// MG-REQ-0535: a move to where the catalog already is says so.
#[test]
fn mg_req_0535_a_catalog_that_is_already_there_stays() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let outcome = mergus(&files, &["catalog", "move", "--to", "sqlite", "--yes"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(
        outcome.stdout,
        "The catalog of this project is of that kind already.\n"
    );
}
