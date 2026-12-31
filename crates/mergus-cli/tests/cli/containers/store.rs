//! A store and operations in a real PostgreSQL: moved there and back (MG-REQ-0535), shared by two
//! computers (MG-REQ-0540.4) and never by two projects (MG-REQ-0538.4). Each test has a database
//! of its own.

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{Environment, FileSystem, Process, ProcessCommand, quote_identifier, sql};
use mergus_security::SecretRef;
use serde_json::Value;

use super::{POSTGRES, output};
use crate::moved_store::committed;
use crate::support::{declare, new_project, published_in, write};
use mergus_sim::WrittenModel;

/// A password that no output may hold. PostgreSQL ignores it here.
pub(super) const PASSWORD: &str = "a-password-that-is-told";

/// The connection string of the new database `name` of the container.
pub(super) fn database(root: &Path, name: &str) -> Option<String> {
    let server = RealEnvironment.var(POSTGRES)?;
    let of = quote_identifier(name);
    for statement in [
        sql!("DROP DATABASE IF EXISTS {of}", of),
        sql!("CREATE DATABASE {of}", of),
    ] {
        psql(root, &server, statement.as_str());
    }
    // The last value of a key is the one that counts.
    Some(format!("{server} password={PASSWORD} dbname={name}"))
}

/// What `psql` prints for `sql`.
pub(super) fn psql(root: &Path, connection: &str, sql: &str) -> String {
    let args = [
        "--no-psqlrc",
        "--set=ON_ERROR_STOP=1",
        "--tuples-only",
        "--no-align",
        "--command",
        sql,
        connection,
    ];
    output(root, "psql", &args, Vec::new()).trim().to_owned()
}

/// `mergus <args>` in `root` with the connection of the secret `lake`: its exit code and what it
/// printed, which never holds the password.
pub(super) fn mergus(root: &Path, lake: &str, args: &[&str]) -> (Option<i32>, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        // Without a connection, the secret has no value.
        env: Some(lake)
            .filter(|lake| !lake.is_empty())
            .map(|lake| {
                let secret = SecretRef::from_name("lake").unwrap();
                (secret.variable(), lake.to_owned())
            })
            .into_iter()
            .collect(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let printed = [output.stdout, output.stderr].concat();
    let printed = String::from_utf8(printed).unwrap();
    assert!(!printed.contains(PASSWORD), "{args:?}: {printed}");
    (output.code, printed)
}

/// [`mergus`], which succeeds.
pub(super) fn done(root: &Path, lake: &str, args: &[&str]) -> String {
    let (code, printed) = mergus(root, lake, args);
    assert_eq!(code, Some(0), "{args:?}: {printed}");
    printed
}

/// A project that publishes `gold.sales.codes`, the rows of a seed.
pub(super) fn project(name: &str) -> PathBuf {
    let root = new_project(name);
    let (seed, id) = ("raw.seed__codes", ["id: int64"]);
    let codes = "SELECT id FROM seed__codes\n";
    let codes = WrittenModel::sql("gold.sales.codes", &[seed], &id, codes);
    declare(&root, &[WrittenModel::external(seed, &id), codes]);
    root
}

/// The ids that `mergus preview` gives of the model of [`project`].
pub(super) fn ids(root: &Path, lake: &str) -> Vec<String> {
    let printed = done(root, lake, &["preview", "gold.sales.codes", "--json"]);
    let last: Value = serde_json::from_str(printed.lines().last().unwrap()).unwrap();
    let rows = &last["result"]["preview"]["untrusted_rows"];
    let mut ids: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row[0]["text"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

/// The table of the current manifest of `root`, with where it is read.
fn table(root: &Path) -> Value {
    manifest(root, "prod")["tables"][0].clone()
}

/// The current manifest of `environment` of `root`.
fn manifest(root: &Path, environment: &str) -> Value {
    let published = published_in(root).join("catalog");
    let read = |path: PathBuf| -> Value {
        serde_json::from_slice(&RealFileSystem.read(&path).unwrap()).unwrap()
    };
    let latest = read(published.join("envs").join(environment).join("latest"));
    let id = latest["manifest_id"].as_str().unwrap();
    read(published.join("manifests").join(format!("{id}.json")))
}

/// The names of the files of `root` that a move keeps from before.
fn former(root: &Path) -> Vec<String> {
    let folders = ["warehouse", "mergus/operations"];
    let paths = folders
        .iter()
        .flat_map(|folder| RealFileSystem.list_dir(&root.join(folder)).unwrap());
    let names = paths.map(|path| path.file_name().unwrap().to_string_lossy().into_owned());
    let mut names: Vec<_> = names.filter(|name| name.ends_with(".sqlite")).collect();
    names.sort();
    names
}

/// `catalog move` to the PostgreSQL of the secret `lake`, without its answer.
pub(super) const THERE: [&str; 6] = [
    "catalog",
    "move",
    "--to",
    "postgres",
    "--catalog-secret",
    "lake",
];

/// Counts the schemas of a store in PostgreSQL.
const SCHEMAS: &str =
    "SELECT count(*) FROM pg_namespace WHERE nspname IN ('warehouse', 'operations')";

#[test]
fn mg_req_0535_a_project_goes_to_postgresql_and_back() {
    let root = project("store-moves");
    let Some(lake) = database(&root, "mergus_e2e_moves") else {
        return;
    };
    let lake = lake.as_str();
    done(&root, lake, &["run"]);
    let there = [&THERE[..], &["--dry-run"]].concat();
    let printed = done(&root, lake, &there);
    assert!(printed.contains("lake"), "{printed}");
    let would = result(&root, lake, &there, "catalog_move");
    assert_eq!(would["from"], "warehouse/catalog.sqlite", "{would}");
    assert_eq!(would["copied"]["tables"], 4, "{would}");
    assert_eq!(would["kept"], serde_json::json!([]), "{would}");
    assert_eq!(would["moved"], false, "{would}");
    assert_eq!(psql(&root, lake, SCHEMAS), "0");

    goes_there(&root, lake);
    goes_on_there(&root, lake);

    // A place that holds a store takes no other one.
    let other = project("store-moves-other");
    done(&other, lake, &["run"]);
    let (code, printed) = mergus(&other, lake, &[&THERE[..], &["--yes"]].concat());
    assert_eq!(code, Some(1), "{printed}");
    assert!(printed.contains("MG-0516"), "{printed}");
    assert_eq!(ids(&other, lake), ["7", "8"]);

    let back = ["catalog", "move", "--to", "sqlite", "--yes"];
    let moved = result(&root, lake, &back, "catalog_move");
    assert_eq!(moved["moved"], true, "{moved}");
    assert_eq!(moved["to"], "warehouse/catalog.sqlite", "{moved}");
    assert_eq!(moved["kept"].as_array().unwrap().len(), 2, "{moved}");
    assert_eq!(psql(&root, lake, SCHEMAS), "0");
    assert!(former(&root).contains(&"catalog.sqlite".to_owned()));
    let told = done(&root, lake, &["doctor"]);
    assert!(told.contains("warehouse_before_sqlite"), "{told}");
    assert_eq!(ids(&root, "no connection is needed"), ["7", "8", "9"]);
    done(&root, "no connection is needed", &["run"]);
}

/// Moves the catalog of `root`: the former files stay, and `project.toml` names the new place.
fn goes_there(root: &Path, lake: &str) {
    done(root, lake, &[&THERE[..], &["--yes"]].concat());
    assert_eq!(psql(root, lake, SCHEMAS), "2");
    assert_eq!(
        former(root),
        [
            "catalog.before-postgresql.sqlite",
            "operations.before-postgresql.sqlite"
        ]
    );
    let toml = RealFileSystem.read(&root.join("code/project.toml"));
    let toml = String::from_utf8(toml.unwrap()).unwrap();
    assert!(toml.contains("secret = \"lake\""), "{toml}");
    assert!(toml.contains("data = \"warehouse/data\""), "{toml}");
    let told = done(root, lake, &["doctor"]);
    assert!(told.contains("catalog.before-postgresql.sqlite"), "{told}");
    // It is there already.
    let moved = result(
        root,
        lake,
        &[&THERE[..], &["--yes"]].concat(),
        "catalog_move",
    );
    assert_eq!(moved["moved"], false, "{moved}");
    assert_eq!(moved["from"], moved["to"], "{moved}");
}

/// The member `name` of the `result` of `mergus <args> --json` in `root`.
fn result(root: &Path, lake: &str, args: &[&str], name: &str) -> Value {
    let printed = done(root, lake, &[args, &["--json"]].concat());
    let last: Value = serde_json::from_str(printed.lines().last().unwrap()).unwrap();
    last["result"][name].clone()
}

/// The project of `root` goes on in PostgreSQL, from the history and the results it had.
fn goes_on_there(root: &Path, lake: &str) {
    let printed = done(root, lake, &["run", "--json"]);
    assert!(printed.contains("\"action\":\"skip\""), "{printed}");
    write(&root.join("code/seeds/codes.csv"), "id\n7\n8\n9\n");
    done(root, lake, &["run"]);
    assert_eq!(ids(root, lake), ["7", "8", "9"]);
    assert_eq!(psql(root, lake, RUNS), "3");
    done(root, lake, &["audit", "verify"]);
    let location = table(root)["location"].as_str().unwrap().to_owned();
    assert!(location.starts_with("ducklake:postgres:"), "{location}");
    assert!(location.contains("mergus_e2e_moves"), "{location}");
    assert!(!location.contains(PASSWORD), "{location}");
    assert!(!location.contains("user"), "{location}");
    let lines = done(root, lake, &["catalog", "open"]);
    assert!(lines.contains("META_SCHEMA 'warehouse'"), "{lines}");
    let open = result(root, lake, &["catalog", "open"], "store_open");
    assert_eq!(open["server"], true, "{open}");
    for line in ["duckdb", "python"].map(|of| open[of].as_array().unwrap()) {
        let last = line.last().unwrap().as_str().unwrap();
        assert!(lines.contains(last), "{open}");
    }
}

/// Counts the runs of operations in PostgreSQL.
const RUNS: &str = "SELECT count(*) FROM operations.runs";

/// `code/project.toml` of the project `name` whose store is in PostgreSQL.
pub(super) fn in_postgresql(root: &Path, name: &str, data: &Path) {
    let text = format!(
        "name = \"{name}\"\n\n[warehouse]\ncatalog = {{ secret = \"lake\" }}\ndata = \"{}\"\n\
         encrypted = true\n\n[seeds.codes]\ncolumns = {{ id = \"BIGINT\" }}\n",
        data.display().to_string().replace('\\', "/")
    );
    write(&root.join("code/project.toml"), &text);
}

/// Runs `computers` at once: each ends well or says that the other one works.
fn run_at_once(computers: [&Path; 2], lake: &str) {
    let both = std::thread::scope(|scope| {
        let ran = computers.map(|root| scope.spawn(|| mergus(root, lake, &["run"])));
        ran.map(|ran| ran.join().unwrap())
    });
    for (code, printed) in &both {
        let known = ["MG-0713", "MG-0515", "MG-0703"];
        let told = known.iter().any(|code| printed.contains(code));
        assert!(*code == Some(0) || told, "{code:?}: {printed}");
    }
    assert!(both.iter().any(|(code, _)| *code == Some(0)), "{both:?}");
}

#[test]
fn mg_req_0532_3_two_computers_share_a_store_and_two_projects_do_not() {
    let root = project("store-shared");
    let Some(lake) = database(&root, "mergus_e2e_shared") else {
        return;
    };
    let lake = lake.as_str();
    let data = root.with_file_name("data of the company");
    in_postgresql(&root, "sales", &data);
    // The same project in another folder is what another computer sees.
    let second = project("store-shared-second");
    in_postgresql(&second, "sales", &data);
    for (root, at) in [(&root, "7"), (&second, "8")] {
        write(&root.join("code/seeds/codes.csv"), &format!("id\n{at}\n"));
    }
    done(&root, lake, &["run"]);
    done(&second, lake, &["run"]);
    assert_eq!(ids(&second, lake), ["8"]);
    // One history for both.
    assert_eq!(psql(&root, lake, RUNS), "2");
    done(&second, lake, &["audit", "verify"]);

    run_at_once([&root, &second], lake);
    done(&root, lake, &["run"]);
    assert_eq!(ids(&root, lake), ["7"]);

    // Another project says whose the store is, and changes nothing: neither with the same data
    // folder, nor with one of its own.
    let versions = "SELECT max(snapshot_id) FROM warehouse.ducklake_snapshot";
    let before = psql(&root, lake, versions);
    for (name, data) in [
        ("same", data.clone()),
        ("own", root.with_file_name("other data")),
    ] {
        let other = project(&format!("store-other-{name}"));
        in_postgresql(&other, "tills", &data);
        let (code, printed) = mergus(&other, lake, &["run"]);
        assert_eq!(code, Some(1), "{printed}");
        assert!(printed.contains("MG-0513"), "{printed}");
        assert!(printed.contains("sales"), "{printed}");
    }
    assert_eq!(psql(&root, lake, versions), before);
}

/// MG-REQ-0530.2 for a store in PostgreSQL: the manifests of before a move name the former place,
/// and what copies them, a promotion and an environment that reuses `prod`, names the one of today.
#[test]
fn mg_req_0535_a_manifest_of_before_a_move_is_placed_today() {
    let root = project("store-promotes");
    let Some(lake) = database(&root, "mergus_e2e_promotes") else {
        return;
    };
    let lake = lake.as_str();
    let toml = root.join("code/project.toml");
    let text = RealFileSystem.read(&toml).unwrap();
    let text = String::from_utf8(text).unwrap();
    write(
        &toml,
        &(text + "\n[environments.staging]\n\n[environments.review]\n"),
    );
    committed(&root);
    done(&root, lake, &["run"]);
    done(&root, lake, &["run", "--env", "staging"]);
    done(&root, lake, &[&THERE[..], &["--yes"]].concat());

    done(&root, lake, &["run", "--env", "review"]);
    assert_placed(&root, "review");
    done(
        &root,
        lake,
        &["promote", "staging", "--to", "prod", "--yes"],
    );
    assert_placed(&root, "prod");
    assert_eq!(ids(&root, lake), ["7", "8"]);
    done(&root, lake, &["run"]);
}

/// Checks that every place that the current manifest of `environment` names is PostgreSQL.
fn assert_placed(root: &Path, environment: &str) {
    let manifest = manifest(root, environment);
    let places = ["tables", "catalogs"].map(|of| manifest[of].as_array().unwrap());
    let places = places.into_iter().flatten().map(|of| &of["location"]);
    for place in places {
        let place = place.as_str().unwrap();
        assert!(place.starts_with("ducklake:postgres:"), "{manifest}");
    }
}

/// MG-REQ-0535.3: a move that stopped once `project.toml` named the schemas left its mark on them,
/// and the next run takes it off.
#[test]
fn mg_req_0535_3_the_next_run_ends_a_move_that_stopped() {
    let root = project("store-marked");
    let Some(lake) = database(&root, "mergus_e2e_marked") else {
        return;
    };
    let lake = lake.as_str();
    done(&root, lake, &["run"]);
    done(&root, lake, &[&THERE[..], &["--yes"]].concat());
    let marks = "SELECT count(*) FROM pg_namespace n JOIN pg_description d ON d.objoid = n.oid \
                 WHERE nspname IN ('warehouse', 'operations')";
    assert_eq!(psql(&root, lake, marks), "0");
    for schema in ["warehouse", "operations"] {
        let mark = format!("COMMENT ON SCHEMA {schema} IS 'mergus: a copy not in use'");
        psql(&root, lake, &mark);
    }
    let naming = root.join("mergus/operations/moving");
    // One that names the former catalog says nothing of this one.
    write(&naming, "warehouse/catalog.sqlite");
    done(&root, lake, &["run"]);
    assert_eq!(psql(&root, lake, marks), "2");
    write(&naming, "{ secret = \"lake\" }");
    done(&root, lake, &["run"]);
    assert_eq!(psql(&root, lake, marks), "0");
    assert!(!RealFileSystem.exists(&naming).unwrap());
}
