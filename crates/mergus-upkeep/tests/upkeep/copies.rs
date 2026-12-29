//! A copy of a project and its stores (MG-REQ-1551), and the hash chains it holds
//! (MG-REQ-1054): each problem is found, and a whole copy has none.

use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch};
use mergus_contracts::Diagnostic;
use mergus_ops::OpsPlace;
use mergus_ports::{Database, Extension, FileSystem};
use mergus_project::read_configuration;
use mergus_sim::{DatabaseFaults, SimDatabase, SimFileSystem};
use mergus_upkeep::{
    CopyToVerify, UpkeepPorts, audit_chain, environment_chain, missing_project, verify,
};

use serde_json::{Value, json};

use crate::support::{
    Ops, PROJECT, ROOT, configuration, id, project, publish_tables, shown, write,
};

/// The directory of the copy.
const COPY: &str = "/copy";

/// The file of the current manifest in the copy.
const MANIFEST: &str =
    "/copy/project/mergus/published/catalog/manifests/22222222222222222222222222222222.json";

/// The state version of the published documents in the copy.
const MARKER: &str = "/copy/project/mergus/published/catalog/state_version";

/// The files whose project published two manifests, and their copy.
fn copied() -> SimFileSystem {
    copied_with(&json!({"catalogs": [], "tables": []}))
}

/// [`copied`], each manifest with the members `catalogs` and `tables` of `held`.
fn copied_with(held: &Value) -> SimFileSystem {
    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "mergus/published/catalog/state_version",
            "{\"state_version\":2}",
        ),
        ("/work/store/catalog.sqlite", "the catalog"),
    ]);
    publish_tables(&files, "12", "2026-12-01T00:00:00.000Z", held);
    copy(&files, Path::new(ROOT), &Path::new(COPY).join("project"));
    copy(
        &files,
        Path::new("/work/store"),
        &Path::new(COPY).join("warehouse"),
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
    let problems = verified(files, (None, None));
    problems.iter().map(said).collect()
}

/// The problems of the copy, whose tables are read with `database` and whose operations with
/// `operations`.
fn verified(
    files: &SimFileSystem,
    (database, ops_database): (Option<&dyn Database>, Option<&dyn Database>),
) -> Vec<Diagnostic> {
    let ports = UpkeepPorts {
        files,
        database,
        ops_database,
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

    for (version, code) in [(1, "MG-1504"), (3, "MG-1501")] {
        let files = copied();
        write(&files, MARKER, &format!("{{\"state_version\":{version}}}"));
        let (found, message) = &problems(&files)[0];
        assert_eq!(found, code);
        let place = MARKER.trim_end_matches("/state_version");
        let said = format!("`{place}` holds state of the state version {version}, ");
        assert!(message.replace('\\', "/").starts_with(&said), "{message}");
    }

    // State without its marker is older state.
    let files = copied();
    files.remove_file(Path::new(MARKER)).unwrap();
    assert_eq!(problems(&files)[0].0, "MG-1504");
}

#[test]
fn mg_req_1551_a_place_that_is_not_in_the_copy_is_named() {
    let files = copied();
    let elsewhere = "name = \"shop\"\n\
                     [warehouse]\nlocation = \"/work/store\"\ndata = \"/work/data\"\n\
                     [files]\nlocation = \"/work/files\"\n\
                     [environments.other.warehouse]\nlocation = \"/work/other\"\n\
                     [environments.staging.warehouse]\nlocation = \"/work/store/staging\"\n\
                     [environments.far.warehouse]\ndata = \"s3://far\"\n\
                     catalog = { secret = \"far\" }\n";
    write(&files, "/copy/project/code/project.toml", elsewhere);
    insta::with_settings!({prepend_module_to_snapshot => false, omit_expression => true}, {
        insta::assert_snapshot!("missing_places", shown(&problems(&files)));
    });

    let manifest = Path::new("/copy/project/code/project.toml");
    let expected = "the place `project` is missing from the copy: \
                    `/copy/project/code/project.toml` does not exist";
    let missing = said(&missing_project(manifest));
    assert_eq!(missing, ("MG-1502".to_owned(), expected.to_owned()));
}

#[test]
fn mg_req_1054_a_changed_manifest_and_a_changed_audit_log_break_their_chains() {
    let files = copied();
    let (root, seen) = (Path::new(ROOT), configuration(&files));
    let chain = environment_chain(&files, root, &seen, "prod").unwrap();
    assert_eq!(chain, (2, Vec::new()));

    let place = OpsPlace::in_project(root);
    assert_eq!(audit_chain("", root, &place), (0, Vec::new()));
    let (entries, broken) = audit_chain("{}\n", root, &place);
    assert_eq!(entries, 1);
    assert_eq!(broken[0].code, "MG-1015");
    let message = broken[0].message.to_string();
    let start = "line 1 of the audit log `mergus/operations/operations.sqlite` breaks";
    assert!(message.starts_with(start), "{message}");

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

/// The audit log of a copy is read from a copy of its operations (MG-REQ-1551.7).
#[test]
fn mg_req_1551_3_the_audit_log_of_the_copy_is_checked() {
    let (files, ops) = (copied(), Ops::new());
    assert!(verified(&files, (None, Some(&ops))).is_empty());
    // The simulated file stands for the real one that DuckDB opens.
    let operations = "/copy/project/mergus/operations/operations.sqlite";
    write(&files, operations, "operations");
    ops.audited("{}");
    let found: Vec<_> = verified(&files, (None, Some(&ops)));
    let codes: Vec<_> = found.iter().map(|found| found.code).collect();
    assert_eq!(codes, ["MG-1015"]);
    let copied = files.read(Path::new("/scratch/operations/operations.sqlite"));
    assert_eq!(copied.unwrap(), b"operations");
}

/// The members of a manifest of `orders`, pinned at the snapshot 42 of the gold of the project.
fn pinned() -> Value {
    json!({
        "catalogs": [
            {"engine": "ducklake", "location": "/work/store/", "snapshot_id": "42"}
        ],
        "tables": [{
            "name": "orders", "physical": "gold.orders__1", "level": "A", "engine": "ducklake",
            "location": "/work/store/", "encrypted": false, "data_version": "42",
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
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let found = || {
        let mut found = verified(&files, (Some(&database), None));
        assert!(found.len() < 2, "{found:?}");
        let found = found.pop()?;
        assert_eq!(found.code, "MG-1503");
        let message = found.message.to_string();
        assert!(message.contains("`orders`"), "{message}");
        Some((message, found.hint.is_some()))
    };
    assert!(found().is_some());
    // The cache lacks an extension: some command that reads the gold fetches it.
    let one: ArrayRef = Arc::new(Int64Array::from(vec![1]));
    let one = RecordBatch::try_from_iter([("1", one)]).unwrap();
    for extension in [Extension::Sqlite, Extension::DuckLake] {
        let (asked, params) = database.queried().pop().unwrap();
        database.record_query(asked.clone(), params.clone(), Vec::new());
        database.record_extension(extension, "1");
        let (message, hint) = found().unwrap();
        assert!(hint, "{message}");
        database.record_query(asked, params, vec![one.clone()]);
        found().unwrap();
    }
    // The copy of the catalog learns where the data is now.
    for _ in 0..3 {
        let (asked, params) = database.executed().pop().unwrap();
        database.record_execute(asked, params, 1);
        found().unwrap();
    }
    // The catalog is attached from a copy of its file, then the table is read.
    let copy = "/scratch/22222222222222222222222222222222/catalog.sqlite";
    assert_eq!(files.read(Path::new(copy)).unwrap(), b"the catalog");
    let attached = database.attached().pop().unwrap();
    assert_eq!(
        attached.metadata.replace('\\', "/"),
        ["sqlite:", copy].concat()
    );
    let (read, params) = database.queried().pop().unwrap();
    assert!(
        read.contains("\"gold\".\"orders__1\" AT (VERSION"),
        "{read}"
    );
    database.record_query(read, params, Vec::new());
    assert_eq!(found(), None);
}

/// MG-REQ-0540.3: the published documents of one person are in no copy, so nothing asks for them.
#[test]
fn mg_req_0540_3_the_environment_of_one_person_is_not_verified() {
    let broken = |environment: &str| {
        let files = copied();
        let declared = format!("{PROJECT}[environments.{environment}]\n");
        write(&files, "/copy/project/code/project.toml", &declared);
        let pointer = format!("/copy/project/mergus/published/catalog/envs/{environment}/latest");
        write(&files, &pointer, "no pointer");
        problems(&files).len()
    };
    assert_eq!((broken("staging") > 0, broken("dev")), (true, 0));
}
