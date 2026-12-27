//! A copy of a project and its stores (MG-REQ-1551), and the hash chains it holds
//! (MG-REQ-1054): each problem is found, and a whole copy has none.

use std::path::{Path, PathBuf};

use mergus_contracts::Diagnostic;
use mergus_ports::FileSystem;
use mergus_project::read_configuration;
use mergus_sim::SimFileSystem;
use mergus_upkeep::{
    CopyToVerify, UpkeepPorts, audit_chain, environment_chain, missing_project, plain, verify,
};

use crate::support::{PROJECT, ROOT, configuration, id, project, publish, shown, write};

/// The directory of the copy.
const COPY: &str = "/copy";

/// The file of the current manifest in the copy.
const MANIFEST: &str = "/copy/gold/catalog/manifests/22222222222222222222222222222222.json";

/// The files whose project published two manifests, and their copy.
fn copied() -> SimFileSystem {
    let files = project(&[
        ("project.toml", PROJECT),
        (".mergus/state_version", "{\"state_version\":1}"),
    ]);
    publish(&files, "12", "2026-12-01T00:00:00.000Z");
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
    let ports = UpkeepPorts {
        files,
        database: None,
        ops_database: None,
    };
    let configuration = read_configuration(files, &Path::new(COPY).join("project")).unwrap();
    let copy = CopyToVerify {
        directory: Path::new(COPY),
        configuration: &configuration,
        scratch: Path::new("/scratch"),
    };
    verify(ports, copy).unwrap().iter().map(said).collect()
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
