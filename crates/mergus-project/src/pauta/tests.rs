//! The `validate` cases of Pauta (`vendor/pauta/conformance/validate.yaml`), and the check that
//! the files copied from its repository are the ones of its commit.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_sim::SimFileSystem;

use super::read_declarations;
use super::yaml::{Node, read};

/// The folder with the documents and the cases of Pauta.
fn vendored() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pauta")
}

/// The files that `node` writes, by their paths; one without text is taken away.
fn files_of(node: Option<&Node>) -> Vec<(String, Option<String>)> {
    let entries = node.map(Node::entries).unwrap_or_default().iter();
    entries
        .map(|entry| (entry.key.clone(), entry.value.text().map(str::to_owned)))
        .collect()
}

/// What is wrong in a project with the files `common` changed by those of the case `case`.
fn broken(common: &Node, case: &Node) -> BTreeSet<(String, String)> {
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for (path, text) in files_of(Some(common))
        .into_iter()
        .chain(files_of(case.get("files")))
    {
        match text {
            Some(text) => files.insert(path, text),
            None => files.remove(&path),
        };
    }
    let system = SimFileSystem::new();
    let root = Path::new("/project");
    for (path, text) in files {
        let path = crate::plain(&root.join(path));
        let folder = path.parent().expect("a file is in a folder");
        system.create_dir_all(folder).expect("the folder is made");
        system
            .write(&path, text.as_bytes())
            .expect("the file is written");
    }
    let (_, faults) = read_declarations(&system, root, "", &[""]).expect("the project is read");
    let faults = faults.into_iter();
    faults
        .map(|fault| (fault.path, fault.rule.to_string()))
        .collect()
}

#[test]
fn mg_req_0600_4_each_case_of_validate_gives_the_errors_it_says() {
    let bytes = RealFileSystem
        .read(&vendored().join("conformance/validate.yaml"))
        .expect("it is there");
    let document = read(&bytes).expect("it is YAML");
    let common = document.get("common").expect("the cases share files");
    let cases = document.get("cases").expect("there are cases").items();
    assert!(!cases.is_empty());
    let mut failed = Vec::new();
    for case in cases {
        let expected = case
            .get("errors")
            .expect("each case says its errors")
            .items();
        let text = |node: &Node, key: &str| node.get(key).and_then(Node::text).map(str::to_owned);
        let expected: BTreeSet<(String, String)> = expected
            .iter()
            .map(|it| {
                (
                    text(it, "file").expect("a file"),
                    text(it, "rule").expect("a rule"),
                )
            })
            .collect();
        let found = broken(common, case);
        if found != expected {
            failed.push(format!(
                "{:?}: {found:?}, not {expected:?}",
                text(case, "name")
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The paths of the files of `folder` and of the folders inside it.
fn files_in(folder: &Path, found: &mut Vec<PathBuf>) {
    for path in RealFileSystem.list_dir(folder).expect("it is a folder") {
        match RealFileSystem.list_dir(&path) {
            Ok(_) => files_in(&path, found),
            Err(_) => found.push(path),
        }
    }
}

/// The copy of Pauta is that of the commit it says, file by file, and has no other.
#[test]
fn mg_req_0600_1_the_copy_of_pauta_is_the_one_of_its_commit() {
    let folder = vendored();
    let source = RealFileSystem
        .read(&folder.join("SOURCE"))
        .expect("it is there");
    let source = String::from_utf8(source).expect("it says its commit");
    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    for line in source.lines() {
        if let Some((hash, path)) = line
            .strip_prefix("file ")
            .and_then(|line| line.split_once(' '))
        {
            expected.insert(path.to_owned(), hash.to_owned());
        }
    }
    let mut paths = Vec::new();
    files_in(&folder, &mut paths);
    let found: BTreeMap<String, String> = paths
        .iter()
        .map(|path| (super::relative(&folder, path), path))
        .filter(|(shown, _)| shown != "SOURCE")
        .map(|(shown, path)| {
            let bytes = RealFileSystem.read(path).expect("it is read");
            (shown, mergus_contracts::hash::sha256_hex(&bytes))
        })
        .collect();
    assert_eq!(found, expected);
    let commit = source.lines().find_map(|line| line.strip_prefix("commit "));
    assert_eq!(commit, Some(super::PAUTA_COMMIT));
}
