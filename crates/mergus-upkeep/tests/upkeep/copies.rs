//! A copy of a project and its stores (MG-REQ-1551), and the hash chains it holds
//! (MG-REQ-1054): each problem is found, and a whole copy has none.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch};
use mergus_contracts::Diagnostic;
use mergus_ports::{Database, Extension, FileSystem};
use mergus_project::read_configuration;
use mergus_sim::{DatabaseFaults, SimDatabase, SimFileSystem};
use mergus_upkeep::{
    CopyToVerify, UpkeepPorts, audit_chain, environment_chain, missing_project, plain, verify,
};

use serde_json::{Value, json};

use crate::support::{PROJECT, ROOT, configuration, id, project, publish_tables, shown, write};

/// The directory of the copy.
const COPY: &str = "/copy";

/// The file of the current manifest in the copy.
const MANIFEST: &str = "/copy/gold/catalog/manifests/22222222222222222222222222222222.json";

/// The files whose project published two manifests, and their copy.
fn copied() -> SimFileSystem {
    copied_with(&json!({"catalogs": [], "tables": []}))
}

/// [`copied`], each manifest with the members `catalogs` and `tables` of `held`.
fn copied_with(held: &Value) -> SimFileSystem {
    let files = project(&[
        ("project.toml", PROJECT),
        (".mergus/state_version", "{\"state_version\":1}"),
    ]);
    publish_tables(&files, "12", "2026-12-01T00:00:00.000Z", held);
    write(
        &files,
        "/work/gold/catalog/state_version",
        "{\"state_version\":1}",
    );
    copy(&files, Path::new(ROOT), &Path::new(COPY).join("project"));
    copy(
        &files,
        Path::new("/work/gold"),
        &Path::new(COPY).join("gold"),
    );
    files
}

/// Copies the directory `from` to `to`.
fn copy(files: &SimFileSystem, from: &Path, to: &Path) {
    files.create_dir_all(to).unwrap();
    for path in files.list_dir(from).unwrap() {
        let copied = to.join(path.file_name().unwrap());
        match files.read(&path) {
            Ok(bytes) => files.write(&copied, &bytes).unwrap(),
            Err(_) => copy(files, &path, &copied),
        }
    }
}

/// The code and the message of each problem of the copy.
fn problems(files: &SimFileSystem) -> Vec<(String, String)> {
    let problems = verified(files, None);
    problems.iter().map(said).collect()
}

/// The problems of the copy, whose tables are read with `database`.
fn verified(files: &SimFileSystem, database: Option<&dyn Database>) -> Vec<Diagnostic> {
    let ports = UpkeepPorts {
        files,
        database,
        ops_database: None,
    };
    let configuration = read_configuration(files, &Path::new(COPY).join("project")).unwrap();
    let copy = CopyToVerify {
        directory: Path::new(COPY),
        configuration: &configuration,
        scratch: Path::new("/scratch"),
    };
    verify(ports, copy).unwrap()
}

/// The code and the message of `problem`.
fn said(problem: &Diagnostic) -> (String, String) {
    (problem.code.to_string(), problem.message.to_string())
}

#[test]
fn mg_req_1551_a_whole_copy_has_no_problem_and_a_torn_one_has() {
    assert_eq!(problems(&copied()), []);

    let files = copied();
    write(
        &files,
        "/copy/project/.mergus/state_version",
        "{\"state_version\":2}",
    );
    write(
        &files,
        "/copy/gold/catalog/state_version",
        "{\"state_version\":2}",
    );
    let newer = |path: &str| {
        let message = format!(
            "`{path}` holds state of state version 2, newer than state version 1 of this binary; \
             use a newer binary"
        );
        ("MG-1501".to_owned(), message)
    };
    let found = problems(&files);
    let expected = [newer("/copy/project/.mergus"), newer("/copy/gold/catalog")];
    assert_eq!(shown(&&found[..2]), shown(&expected));

    // Older state, which 0.8 did not mark, is what `mergus migrate` brings up to date.
    let files = copied();
    write(&files, "/copy/project/.mergus/work/kept", "");
    for marker in [
        "project/.mergus/state_version",
        "gold/catalog/state_version",
    ] {
        files.remove_file(&Path::new(COPY).join(marker)).unwrap();
    }
    assert_eq!(problems(&files), []);
}

#[test]
fn mg_req_1551_a_place_that_is_not_in_the_copy_is_named() {
    let files = copied();
    let elsewhere = "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"/work/gold\"\n\
                     data_path = \"/work/data\"\n[ops]\nprofile = \"local\"\nlocation = \"/work/ops\"\n\
                     [environments.dev.gold]\nprofile = \"local\"\nlocation = \"/srv/dev\"\n\
                     [environments.staging.gold]\nprofile = \"local\"\nlocation = \"/work/gold\"\n\
                     [environments.far.gold]\nprofile = \"cloud\"\nlocation = \"s3://far\"\n\
                     catalog = { secret = \"far\" }\n";
    write(&files, "/copy/project/project.toml", elsewhere);
    insta::with_settings!({prepend_module_to_snapshot => false, omit_expression => true}, {
        insta::assert_snapshot!("missing_places", shown(&problems(&files)));
    });

    let manifest = Path::new("/copy/project/project.toml");
    let expected = "the place `project` is missing from the copy: `/copy/project/project.toml` \
                    does not exist";
    let missing = said(&missing_project(manifest));
    assert_eq!(missing, ("MG-1502".to_owned(), expected.to_owned()));
    let path = plain(Path::new("/copy/./project/../gold"));
    assert_eq!(path, PathBuf::from("/copy/gold"));
}

#[test]
fn mg_req_1054_a_changed_manifest_and_a_changed_audit_log_break_their_chains() {
    let files = copied();
    let (root, seen) = (Path::new(ROOT), configuration(&files));
    let chain = environment_chain(&files, root, &seen, "prod").unwrap();
    assert_eq!(chain, (2, Vec::new()));

    let audit = root.join(".mergus/audit.jsonl");
    assert_eq!(audit_chain(&files, root, &audit).unwrap(), (0, Vec::new()));
    write(&files, ".mergus/audit.jsonl", "{}\n");
    let (entries, broken) = audit_chain(&files, root, &audit).unwrap();
    assert_eq!(entries, 1);
    let place = broken[0].location.as_ref().unwrap();
    assert_eq!(
        (place.file.as_str(), place.line),
        (".mergus/audit.jsonl", Some(1))
    );
    assert_eq!(broken[0].code, "MG-1015");
    let message = &broken[0].message;
    assert!(
        message
            .to_string()
            .starts_with("line 1 of the audit log `.mergus/audit.jsonl` breaks"),
        "{message}"
    );

    let manifest = String::from_utf8(files.read(Path::new(MANIFEST)).unwrap()).unwrap();
    write(&files, MANIFEST, &manifest.replace("0af7", "1af7"));
    let found = problems(&files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "MG-1016");
    let named = format!(
        "the manifest `{}` of the environment `prod`",
        id('2').as_str()
    );
    assert!(found[0].1.starts_with(&named), "{found:?}");
}

/// The members of a manifest of `orders`, pinned at the snapshot 42 of the gold of the project.
fn pinned() -> Value {
    json!({
        "catalogs": [
            {"engine": "ducklake", "location": "/work/gold/", "snapshot_id": "42"}
        ],
        "tables": [{
            "name": "orders", "physical": "orders__1", "level": "A", "engine": "ducklake",
            "location": "/work/gold/", "encrypted": false, "data_version": "42",
            "data_token": "42", "row_count": 2, "live": false,
            "freshness": {"data_as_of": "2026-11-20T00:00:00.000Z", "fresh": "1h"},
            "pin": {"kind": "ducklake_snapshot", "snapshot_id": "42"},
            "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
            "health": {"status": "healthy"}
        }]
    })
}

/// The database answers one more statement each time, until the table is read at its version.
#[test]
fn mg_req_1551_3_a_pinned_table_that_cannot_be_read_is_named() {
    let files = copied_with(&pinned());
    let catalog = "/copy/gold/catalog.ducklake";
    write(&files, catalog, "the catalog");
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let found = || {
        let mut found = verified(&files, Some(&database));
        assert!(found.len() < 2, "{found:?}");
        let found = found.pop()?;
        assert_eq!(found.code, "MG-1503");
        let message = found.message.to_string();
        assert!(message.contains("`orders`"), "{message}");
        Some((message, found.hint.is_some()))
    };
    assert!(found().is_some());
    // The cache has no DuckLake: some command that reads the gold fetches it.
    let (asked, params) = database.queried().pop().unwrap();
    database.record_query(asked.clone(), params.clone(), Vec::new());
    database.record_extension(Extension::DuckLake, "1");
    let (message, hint) = found().unwrap();
    assert!(hint, "{message}");
    let one: ArrayRef = Arc::new(Int64Array::from(vec![1]));
    let one = RecordBatch::try_from_iter([("1", one)]).unwrap();
    database.record_query(asked, params, vec![one]);
    assert!(!found().unwrap().1);
    // The catalog is attached from a copy of its file, then the table is read.
    let copy = "/scratch/22222222222222222222222222222222/catalog.ducklake";
    assert_eq!(files.read(Path::new(copy)).unwrap(), b"the catalog");
    let (attach, params) = database.executed().pop().unwrap();
    // Windows joins the parts of a path with `\`, which the debug form writes twice.
    let given = format!("{params:?}").replace("\\\\", "/");
    assert!(given.contains(copy), "{given}");
    database.record_execute(attach, params, 0);
    assert!(!found().unwrap().1);
    let (read, params) = database.queried().pop().unwrap();
    assert!(
        read.contains("\"gold\".\"orders__1\" AT (VERSION"),
        "{read}"
    );
    database.record_query(read, params, Vec::new());
    assert_eq!(found(), None);
}
