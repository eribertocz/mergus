//! MG-REQ-1541, MG-REQ-1546.2: the real binary checks the state version before a command that
//! needs state, and leaves state of another version as it is.

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{EntryKind, FileSystem, Process, ProcessCommand};

/// A project whose gold is local, in `gold/`.
const PROJECT: &str = "name = \"sales\"\n\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n";

/// A pending record as 0.8 wrote it: no `state_version`.
const RECORD_0_8: &str =
    r#"{"manifest_id":"1111111111111111111111111111111a","run_id":"r08","tables":["gold.a"]}"#;

/// What the real binary did: its exit code, standard output and standard error.
pub struct Ran {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Runs the real binary with `args` in `root`.
pub fn mergus(root: &Path, args: &[&str]) -> Ran {
    mergus_with(root, args, Vec::new())
}

/// [`mergus`] with the environment variables `env` besides those of the tests.
pub fn mergus_with(root: &Path, args: &[&str], env: Vec<(String, String)>) -> Ran {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env,
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    Ran {
        code: output.code,
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Every file under `root` and its bytes, by path relative to `root`, except `skip`.
pub fn snapshot(root: &Path, skip: &[&str]) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for path in RealFileSystem.list_dir(&dir).unwrap() {
            // The relative path with `/` between its parts, on every system.
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if skip.iter().any(|skipped| relative.starts_with(skipped)) {
                continue;
            }
            if RealFileSystem.entry(&path).unwrap().kind == EntryKind::Directory {
                stack.push(path);
            } else {
                files.insert(relative, RealFileSystem.read(&path).unwrap());
            }
        }
    }
    files
}

/// The path `relative`, whose parts are separated by `/`, under `root`, joined part by part
/// as the binary joins it on every system.
pub fn at(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// A new, empty directory for the test `name`.
pub fn scratch(name: &str) -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("mergus-cli-{name}"))
}

pub fn write(path: &Path, bytes: &[u8]) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, bytes).unwrap();
}

/// A project with state as 0.8 left it: `.mergus/work/`, a manifest and a pending record in
/// its catalog, and no `state_version` file anywhere.
fn project_0_8(name: &str) -> PathBuf {
    let root = scratch(name);
    write(&root.join("project.toml"), PROJECT.as_bytes());
    RealFileSystem
        .create_dir_all(&at(&root, ".mergus/work/candidates"))
        .unwrap();
    write(&at(&root, "gold/catalog/manifests/m.json"), b"{}");
    write(
        &at(&root, "gold/catalog/envs/prod/pending/r08.json"),
        RECORD_0_8.as_bytes(),
    );
    root
}

#[test]
fn mg_req_1541_state_version_checked() {
    // MG-REQ-1541.2, MG-REQ-1546.2: state of version 0 stops a command that needs state with
    // MG-1504, which names both versions and how to begin again; nothing is written.
    let root = project_0_8("state-older");
    let before = snapshot(&root, &[]);
    let ran = mergus(&root, &["status"]);
    assert_eq!(ran.code, Some(1), "{}", ran.stderr);
    assert!(ran.stderr.contains("MG-1504"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 0"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 2"), "{}", ran.stderr);
    assert!(ran.stderr.contains("to begin again"), "{}", ran.stderr);
    let ran = mergus(&root, &["run"]);
    assert_eq!(ran.code, Some(1), "{}", ran.stderr);
    assert!(ran.stderr.contains("MG-1504"), "{}", ran.stderr);
    assert_eq!(snapshot(&root, &[]), before);
    // A command that needs no state is not checked.
    let ran = mergus(&root, &["validate"]);
    assert!(!ran.stderr.contains("MG-1504"), "{}", ran.stderr);

    // MG-REQ-1541.3: state of a newer version stops it with MG-1501, naming both versions.
    write(
        &at(&root, ".mergus/state_version"),
        br#"{"state_version":3}"#,
    );
    let before = snapshot(&root, &[]);
    let ran = mergus(&root, &["status"]);
    assert_eq!(ran.code, Some(1), "{}", ran.stderr);
    assert!(ran.stderr.contains("MG-1501"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 3"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 2"), "{}", ran.stderr);
    assert_eq!(snapshot(&root, &[]), before);
    fresh_state_is_marked();
}

/// MG-REQ-1541.1: a project with no state yet is not refused; a command that only reads marks
/// nothing, and the first that writes state marks it.
fn fresh_state_is_marked() {
    let fresh = scratch("state-fresh");
    write(&fresh.join("project.toml"), PROJECT.as_bytes());
    let ran = mergus(&fresh, &["status"]);
    assert!(!ran.stderr.contains("MG-1504"), "{}", ran.stderr);
    assert!(
        !RealFileSystem
            .exists(&at(&fresh, ".mergus/state_version"))
            .unwrap()
    );
    let ran = mergus(&fresh, &["run"]);
    assert!(!ran.stderr.contains("MG-1504"), "{}", ran.stderr);
    assert_eq!(
        RealFileSystem
            .read(&at(&fresh, ".mergus/state_version"))
            .unwrap(),
        br#"{"state_version":2}"#
    );
}
