//! MG-REQ-1304 and MG-REQ-1350: `mergus new model` and `mergus add source`.

use std::path::Path;

use mergus_ports::FileSystem;

use super::{PROJECT, ROOT, exists, mergus, mergus_in, project, text};

/// The Python model `orders` of MG-REQ-1350.1.
const PYTHON: &str = "import polars as pl\n\
                      \n\
                      \n\
                      def model() -> pl.LazyFrame:\n    \
                      return pl.LazyFrame({\"id\": [1]})\n";

/// The source `crm` of MG-REQ-1350.2.
const SOURCE: &str = "#:schema https://mergus.dev/schemas/source.schema.json\n\
                      kind = \"database\"\n\
                      engine = \"postgresql\"\n\
                      connection = { secret = \"crm\" }\n";

#[test]
fn mg_req_1304_scaffolding_commands() {
    let files = project(&[("code/project.toml", PROJECT)]);
    for args in [
        &["new", "model", "orders"][..],
        &["new", "model", "events", "--py"],
        &["new", "model", "--gold", "sales", "customers"],
        &["add", "source", "crm"],
    ] {
        let outcome = mergus(&files, args);
        assert_eq!(outcome.exit, 0, "{args:?}: {outcome:?}");
    }
    for path in [
        "code/models/orders.sql",
        "code/models/events.py",
        "code/models/gold/sales/customers.sql",
        "code/sources/crm.toml",
    ] {
        assert!(exists(&files, path), "{path}");
    }
    assert!(
        text(&files, "code/sources/crm.toml")
            .unwrap()
            .contains("connection = { secret = \"crm\" }\n")
    );
    let validated = mergus(&files, &["validate", "--json"]);
    assert_eq!(validated.exit, 0, "{validated:?}");

    let below = format!("{ROOT}/code/models/gold");
    let outcome = mergus_in(&files, &below, &["new", "model", "refunds"], None);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert!(
        exists(&files, "code/models/refunds.sql"),
        "relative to the project root"
    );
    let nowhere = mergus(&project(&[]), &["add", "source", "crm", "--json"]);
    assert_eq!(nowhere.of("diagnostic")[0]["code"], "MG-1302");
}

#[test]
fn mg_req_1350_scaffolding_files() {
    scaffolding_files_1();
    scaffolding_files_2();
    scaffolding_files_3();
}

/// MG-REQ-1350.1: the model files.
fn scaffolding_files_1() {
    let files = project(&[("code/project.toml", PROJECT)]);
    assert_eq!(mergus(&files, &["new", "model", "orders"]).exit, 0);
    assert_eq!(
        text(&files, "code/models/orders.sql").unwrap(),
        "SELECT 1 AS id\n"
    );
    assert_eq!(mergus(&files, &["new", "model", "items", "--sql"]).exit, 0);
    assert_eq!(
        text(&files, "code/models/items.sql").unwrap(),
        "SELECT 1 AS id\n"
    );
    let gold = ["new", "model", "customers", "--gold", "sales"];
    assert_eq!(mergus(&files, &gold).exit, 0);
    let path = "code/models/gold/sales/customers.sql";
    assert_eq!(text(&files, path).unwrap(), "SELECT 1 AS id\n");

    let files = project(&[("code/project.toml", PROJECT)]);
    assert_eq!(mergus(&files, &["new", "model", "orders", "--py"]).exit, 0);
    assert_eq!(text(&files, "code/models/orders.py").unwrap(), PYTHON);
    assert!(!exists(&files, "code/models/orders.sql"));
    let both = mergus(&files, &["new", "model", "x", "--py", "--sql", "--json"]);
    assert_eq!(
        (both.exit, both.of("diagnostic")[0]["code"].as_str()),
        (1, Some("MG-1301"))
    );
}

/// MG-REQ-1350.2: the source file.
fn scaffolding_files_2() {
    let files = project(&[("code/project.toml", PROJECT)]);
    assert_eq!(mergus(&files, &["add", "source", "crm"]).exit, 0);
    assert_eq!(text(&files, "code/sources/crm.toml").unwrap(), SOURCE);
}

/// The single diagnostic code of `mergus <args> --json` on `files`, after checking the exit
/// code is 1.
fn code(files: &dyn FileSystem, args: &[&str]) -> String {
    let mut args = args.to_vec();
    args.push("--json");
    let outcome = mergus(files, &args);
    assert_eq!(outcome.exit, 1, "{args:?}: {outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    diagnostics[0]["code"].as_str().unwrap().to_owned()
}

/// An existing source `crm`.
const CRM: &str = "kind = \"database\"\nengine = \"postgresql\"\n";

// size: one table: each file a command makes, with its text
/// MG-REQ-1350.3: invalid and taken names, existing files, `--dry-run`.
fn scaffolding_files_3() {
    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/staging/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {\"1\": int32}\n",
        ),
        ("code/models/staging/orders.sql", "select 1"),
        ("code/sources/crm.toml", CRM),
    ]);
    let cases: [(&[&str], &str); 6] = [
        (&["new", "model", "all orders"], "MG-1305"),
        (&["new", "model", "items", "--gold", "the/sales"], "MG-1305"),
        (&["add", "source", "my-crm"], "MG-1305"),
        (&["new", "model", "orders"], "MG-1306"),
        (&["new", "model", "orders", "--py"], "MG-1306"),
        (&["add", "source", "crm"], "MG-1307"),
    ];
    for (args, expected) in cases {
        assert_eq!(code(&files, args), expected, "{args:?}");
    }
    let staging = format!("{ROOT}/code/models/staging");
    let existing = mergus_in(
        &files,
        &staging,
        &["new", "model", "orders", "--json"],
        None,
    );
    assert_eq!(existing.exit, 1);
    assert_eq!(text(&files, "code/sources/crm.toml").unwrap(), CRM);
    assert!(
        !exists(&files, "code/models/Orders.sql") && !exists(&files, "code/sources/my-crm.toml")
    );
    let human = mergus(&files, &["new", "model", "all orders"]);
    assert!(
        human.stderr.contains("`all_orders`"),
        "the valid name: {}",
        human.stderr
    );

    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\n\
             code: {python: {file: orders.py, function: orders}}\ncolumns: {id: int64}\n",
        ),
        ("code/models/orders.py", ""),
    ]);
    assert_eq!(code(&files, &["new", "model", "orders", "--py"]), "MG-1307");

    let refused = super::project::ReadOnly {
        inner: project(&[("code/project.toml", PROJECT)]),
        changes: std::sync::Mutex::new(Vec::new()),
    };
    assert_eq!(code(&refused, &["add", "source", "crm"]), "MG-1308");

    dry_run();
}

/// `--dry-run` lists the files and writes none.
fn dry_run() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let cases: [(&[&str], &str); 3] = [
        (
            &["new", "model", "orders", "--dry-run"],
            "code/models/orders.model.yaml\ncode/models/orders.sql\n",
        ),
        (
            &["new", "model", "c", "--gold", "s", "--dry-run"],
            "code/models/gold/s/c.model.yaml\ncode/models/gold/s/c.sql\n",
        ),
        (
            &["add", "source", "crm", "--dry-run"],
            "code/sources/crm.toml\n",
        ),
    ];
    for (args, listed) in cases {
        let outcome = mergus(&files, args);
        assert_eq!(
            (outcome.exit, outcome.stdout.as_str()),
            (0, listed),
            "{args:?}"
        );
    }
    let root = files.list_dir(Path::new(ROOT)).unwrap();
    let written = files.list_dir(&root[0]).unwrap();
    assert_eq!(written, [Path::new(ROOT).join("code/project.toml")]);
    assert_eq!(root, [Path::new(ROOT).join("code")], "nothing written");

    let empty = project(&[]);
    let outcome = mergus(&empty, &["init", "--dry-run"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(
        outcome.stdout,
        "Who can open the store can read all of it, raw too. The catalog is protected by the disk \
         of this computer, or by the users of PostgreSQL.\n\
         The disk of this folder is not encrypted, or Mergus cannot tell. Only the disk protects \
         the catalog, `files/` and data that is not encrypted.\n\
         code/project.toml\ncode/models/\ncode/sources/\n"
    );
    assert!(empty.list_dir(Path::new(ROOT)).unwrap().is_empty());
    let taken = project(&[("code/project.toml", PROJECT)]);
    assert_eq!(code(&taken, &["init", "--dry-run"]), "MG-1307");
    assert_eq!(
        code(&taken, &["new", "model", "not one", "--dry-run"]),
        "MG-1305"
    );
}
