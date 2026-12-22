//! MG-REQ-1541, MG-REQ-1552, MG-REQ-1553: the real binary checks the state version before a
//! command that needs state, and `mergus migrate` brings 0.8 state to it after a backup, again
//! and again, and restores it with `--rollback`.

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{EntryKind, FileSystem, Process, ProcessCommand, Random};
use serde_json::Value;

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

/// The one JSON object `migrate --json` with `args` printed alone, after checking it ended
/// with 0.
pub fn migrate(root: &Path, args: &[&str]) -> Value {
    let mut all = vec!["migrate", "--json"];
    all.extend(args);
    let ran = mergus(root, &all);
    assert_eq!(ran.code, Some(0), "{all:?}: {}{}", ran.stdout, ran.stderr);
    assert_eq!(ran.stdout.lines().count(), 1, "{}", ran.stdout);
    serde_json::from_str(&ran.stdout).unwrap()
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
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-cli-{name}-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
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
    // MG-REQ-1541.2: state of version 0 stops a command that needs state with MG-1504, which
    // names both versions and `mergus migrate`; nothing is written.
    let root = project_0_8("state-older");
    let before = snapshot(&root, &[]);
    let ran = mergus(&root, &["status"]);
    assert_eq!(ran.code, Some(1), "{}", ran.stderr);
    assert!(ran.stderr.contains("MG-1504"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 0"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 1"), "{}", ran.stderr);
    assert!(ran.stderr.contains("mergus migrate"), "{}", ran.stderr);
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
        br#"{"state_version":2}"#,
    );
    let ran = mergus(&root, &["status"]);
    assert_eq!(ran.code, Some(1), "{}", ran.stderr);
    assert!(ran.stderr.contains("MG-1501"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 2"), "{}", ran.stderr);
    assert!(ran.stderr.contains("state version 1"), "{}", ran.stderr);

    // MG-REQ-1541.1: a project with no state yet is not refused; a command that only reads
    // marks nothing, and the first that writes state marks it.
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
        br#"{"state_version":1}"#
    );
}

#[test]
fn mg_req_1553_migrate_command() {
    let root = project_0_8("migrate");
    let before = snapshot(&root, &[]);
    let changed = [
        at(&root, ".mergus/state_version"),
        at(&root, "gold/catalog/envs/prod/pending/r08.json"),
        at(&root, "gold/catalog/state_version"),
    ];
    let mut expected: Vec<String> = changed.iter().map(|p| p.display().to_string()).collect();
    expected.sort();

    // MG-REQ-1553.2: `--dry-run` lists the files and writes nothing.
    let dry = migrate(&root, &["--dry-run"]);
    assert_eq!(dry["from"], 0);
    assert_eq!(dry["to"], 1);
    assert_eq!(dry["backup"], Value::Null);
    assert_eq!(dry["changed"], serde_json::json!(expected));
    assert_eq!(snapshot(&root, &[]), before);

    // MG-REQ-1553.1, .2, .4: it backs up, then migrates; manifests are never rewritten.
    let done = migrate(&root, &[]);
    let backup = at(&root, ".mergus/backup/state-0");
    assert_eq!(done["from"], 0);
    assert_eq!(done["to"], 1);
    assert_eq!(done["backup"], backup.display().to_string());
    assert_eq!(done["changed"], serde_json::json!(expected));
    assert!(RealFileSystem.exists(&backup.join("index.json")).unwrap());
    let record = RealFileSystem
        .read(&at(&root, "gold/catalog/envs/prod/pending/r08.json"))
        .unwrap();
    assert!(
        String::from_utf8(record)
            .unwrap()
            .contains(r#""state_version":1"#)
    );
    assert_eq!(
        RealFileSystem
            .read(&at(&root, "gold/catalog/manifests/m.json"))
            .unwrap(),
        b"{}"
    );
    let ran = mergus(&root, &["status"]);
    assert!(!ran.stderr.contains("MG-1504"), "{}", ran.stderr);

    check_rollback(&root, before, &backup);
}

/// MG-REQ-1553.3: `--rollback` restores the backup and removes the files the migration
/// created: the state of `root` is `before` again, at version 0.
fn check_rollback(root: &Path, before: BTreeMap<String, Vec<u8>>, backup: &Path) {
    let restored = migrate(root, &["--rollback"]);
    assert_eq!(restored["from"], 1);
    assert_eq!(restored["to"], 0);
    assert_eq!(restored["backup"], backup.display().to_string());
    let after = snapshot(root, &[".mergus/backup", ".mergus/ops"]);
    for (path, bytes) in &before {
        assert_eq!(after.get(path), Some(bytes), "{path}");
    }
    assert!(!after.contains_key(".mergus/state_version"));
    assert!(!after.contains_key("gold/catalog/state_version"));
    let ran = mergus(root, &["status"]);
    assert!(ran.stderr.contains("MG-1504"), "{}", ran.stderr);
}

#[test]
fn mg_req_1552_migrate_resumes_and_is_idempotent() {
    // MG-REQ-1552.2: a migration interrupted after it rewrote the pending record, before it
    // wrote the markers, is completed by the next run.
    let root = project_0_8("migrate-again");
    let record = at(&root, "gold/catalog/envs/prod/pending/r08.json");
    let migrated = RECORD_0_8.replace(r#""run_id""#, r#""state_version":1,"run_id""#);
    write(&record, migrated.as_bytes());
    let done = migrate(&root, &[]);
    let mut markers = vec![
        at(&root, ".mergus/state_version").display().to_string(),
        at(&root, "gold/catalog/state_version")
            .display()
            .to_string(),
    ];
    markers.sort();
    assert_eq!(done["changed"], serde_json::json!(markers));

    // Run again on migrated state, it changes nothing and ends with 0.
    let state = snapshot(&root, &[]);
    let again = migrate(&root, &[]);
    assert_eq!(again["from"], 1);
    assert_eq!(again["to"], 1);
    assert_eq!(again["backup"], Value::Null);
    assert_eq!(again["changed"], serde_json::json!([]));
    assert_eq!(snapshot(&root, &[]), state);
}

#[test]
fn mg_req_1553_backup_keeps_the_ops_write_ahead_log() {
    // MG-REQ-1553.2, .3: the ops database is copied with the write-ahead log DuckDB keeps
    // beside it, and restored with it; a log written since is not left beside the restored
    // database.
    let root = project_0_8("migrate-wal");
    let database = at(&root, ".mergus/ops/ops.duckdb");
    let log = at(&root, ".mergus/ops/ops.duckdb.wal");
    write(&database, b"database");
    write(&log, b"committed");
    let done = migrate(&root, &[]);
    let backup = PathBuf::from(done["backup"].as_str().unwrap());
    assert_eq!(
        RealFileSystem.read(&backup.join("ops.duckdb.wal")).unwrap(),
        b"committed"
    );
    write(&log, b"later");
    migrate(&root, &["--rollback"]);
    assert_eq!(RealFileSystem.read(&database).unwrap(), b"database");
    assert_eq!(RealFileSystem.read(&log).unwrap(), b"committed");

    // A backup taken without a log leaves none beside the restored database.
    let root = project_0_8("migrate-no-wal");
    let database = at(&root, ".mergus/ops/ops.duckdb");
    let log = at(&root, ".mergus/ops/ops.duckdb.wal");
    write(&database, b"database");
    migrate(&root, &[]);
    write(&log, b"later");
    migrate(&root, &["--rollback"]);
    assert!(!RealFileSystem.exists(&log).unwrap());
}
