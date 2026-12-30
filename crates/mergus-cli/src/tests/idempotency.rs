//! MG-REQ-1313: idempotency keys.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mergus_contracts::hash::sha256_hex;
use mergus_ports::{FileLock, FileSystem, PortError};
use mergus_sim::{SimFileSystem, SimRandom};
use serde_json::Value;

use super::run::{orders, run_on_duckdb};
use super::{PROJECT, ROOT, Setup, exists, extended, mergus, project, text, work, worked};
use crate::idempotency::Tee;

// size: one key: its first run, its second and the one that differs
#[test]
fn mg_req_1313_same_key_has_no_second_effect() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let first = mergus(
        &files,
        &["new", "model", "orders", "--idempotency-key", "k1"],
    );
    assert_eq!(first.exit, 0, "{first:?}");
    assert!(exists(&files, "code/models/orders.sql"));
    let record = worked(&format!("idempotency/{}.json", sha256_hex(b"k1")));
    let stored: Value = serde_json::from_str(&text(&files, &record).unwrap()).unwrap();
    assert_eq!(stored["exit_code"], 0);

    // The same key and arguments: the first result again, and no new file.
    for end in ["sql", "model.yaml"] {
        let path = format!("code/models/orders.{end}");
        files.remove_file(&Path::new(ROOT).join(path)).unwrap();
    }
    let second = mergus(
        &files,
        &["new", "model", "orders", "--idempotency-key", "k1"],
    );
    assert_eq!(second, first);
    assert!(!exists(&files, "code/models/orders.sql"));

    // The same key with other arguments fails and does nothing.
    let other = mergus(
        &files,
        &["new", "model", "customers", "--idempotency-key", "k1"],
    );
    assert_eq!(other.exit, 1, "{other:?}");
    assert!(other.stderr.contains("MG-1314"), "{other:?}");
    assert!(!exists(&files, "code/models/customers.sql"));

    claimed_key_has_no_effect();
    cancelled_call_runs_again();
    yes_is_not_compared();
}

/// MG-REQ-1313.3 from phase 0.8: `--yes` is not one of the arguments compared
/// (MG-REQ-1307.5); a refused confirmation is not kept, which
/// `mg_req_1307_irreversible_actions_confirm` checks on `rollback`.
fn yes_is_not_compared() {
    let files = project(&[]);
    let args = ["init", "--name", "shop", "--idempotency-key", "y1"];
    let first = mergus(&files, &args);
    assert_eq!(first.exit, 0, "{first:?}");
    let with_yes = [&args[..], &["--yes"]].concat();
    assert_eq!(mergus(&files, &with_yes), first);
}

/// A simulated file system whose locks are exclusive, kept in memory.
struct Locking {
    files: SimFileSystem,
    held: Arc<Mutex<BTreeSet<PathBuf>>>,
}

/// Releases its path when dropped.
struct Held {
    path: PathBuf,
    held: Arc<Mutex<BTreeSet<PathBuf>>>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.held.lock().unwrap().remove(&self.path);
    }
}

impl FileSystem for Locking {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.files.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write(path, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write_new(path, contents)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_file(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.files.rename(from, to)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.files.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.files.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.files.exists(path)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        if !self.held.lock().unwrap().insert(path.to_path_buf()) {
            return Ok(None);
        }
        let held = Held {
            path: path.to_path_buf(),
            held: Arc::clone(&self.held),
        };
        Ok(Some(FileLock::new(Box::new(held))))
    }
}

/// MG-REQ-1313.2: a call that finds its key held by a call still running fails with MG-1315,
/// exit code 3, and does nothing; once the holder ends, the key runs, then replays.
fn claimed_key_has_no_effect() {
    let files = Locking {
        files: project(&[("code/project.toml", PROJECT)]),
        held: Arc::default(),
    };
    let args = ["new", "model", "orders", "--idempotency-key", "c1"];
    let lock = work(&format!("idempotency/{}.lock", sha256_hex(b"c1")));
    let running = files.lock(&lock).unwrap().unwrap();
    let claimed = mergus(&files, &args);
    assert_eq!(claimed.exit, 3, "{claimed:?}");
    assert!(claimed.stderr.contains("MG-1315"), "{claimed:?}");
    assert!(!exists(&files, "code/models/orders.sql"));
    let record = worked(&format!("idempotency/{}.json", sha256_hex(b"c1")));
    assert!(!exists(&files, &record));

    // The holder ends: the key runs, and the next call replays its result.
    drop(running);
    let ran = mergus(&files, &args);
    assert_eq!(ran.exit, 0, "{ran:?}");
    assert!(exists(&files, "code/models/orders.sql"));
    assert!(files.held.lock().unwrap().is_empty());
    assert_eq!(mergus(&files, &args), ran);
}

/// MG-REQ-1313.3: a cancelled call, exit code 7, keeps no result, so its retry runs again.
fn cancelled_call_runs_again() {
    let files = orders();
    let args = ["run", "--json", "--idempotency-key", "x1"];
    let database = extended();
    let random = SimRandom::new(7);
    let cancelled = Setup {
        files: &files,
        cwd: ROOT,
        args: &args,
        vars: &[],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_cancelled(&database);
    assert_eq!(cancelled.exit, 7, "{cancelled:?}");
    let record = worked(&format!("idempotency/{}.json", sha256_hex(b"x1")));
    assert!(!exists(&files, &record), "{cancelled:?}");

    let retried = run_on_duckdb(&files, &args);
    assert_eq!(retried.exit, 0, "{retried:?}");
    assert_eq!(retried.of("run_finished")[0]["exit_code"], 0);
    let stored: Value = serde_json::from_str(&text(&files, &record).unwrap()).unwrap();
    assert_eq!(stored["exit_code"], 0);
}

#[test]
fn mg_req_1313_record_is_written_whole_or_not_at_all() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let record = worked(&format!("idempotency/{}.json", sha256_hex(b"k1")));
    // The process dies just before the record is moved into place: no record, not a
    // truncated one, is left.
    files.crash_before_next_rename();
    let crashed = mergus(
        &files,
        &["new", "model", "orders", "--idempotency-key", "k1"],
    );
    assert!(exists(&files, "code/models/orders.sql"), "{crashed:?}");
    // What is left is the claim, whole: valid JSON with no result.
    let claim: Value = serde_json::from_str(&text(&files, &record).unwrap()).unwrap();
    assert!(claim.get("exit_code").is_none(), "{claim}");

    let kept = mergus(
        &files,
        &["new", "model", "customers", "--idempotency-key", "k2"],
    );
    assert_eq!(kept.exit, 0, "{kept:?}");
    let record = worked(&format!("idempotency/{}.json", sha256_hex(b"k2")));
    let stored: Value = serde_json::from_str(&text(&files, &record).unwrap()).unwrap();
    assert_eq!(stored["exit_code"], 0);
}

#[test]
fn mg_req_1313_crash_after_effect_does_not_repeat() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let args = ["new", "model", "orders", "--idempotency-key", "k1"];
    // The command has its effect, then the process dies before its result is kept.
    files.crash_before_next_rename();
    let crashed = mergus(&files, &args);
    assert!(exists(&files, "code/models/orders.sql"), "{crashed:?}");
    for end in ["sql", "model.yaml"] {
        let path = format!("code/models/orders.{end}");
        files.remove_file(&Path::new(ROOT).join(path)).unwrap();
    }

    // The key is still claimed: a retry fails with MG-1315, exit code 3, and has no effect.
    let retried = mergus(&files, &args);
    assert_eq!(retried.exit, 3, "{retried:?}");
    assert!(retried.stderr.contains("MG-1315"), "{retried:?}");
    assert!(!exists(&files, "code/models/orders.sql"), "{retried:?}");

    // The same key with other arguments is still refused with MG-1314.
    let other = mergus(
        &files,
        &["new", "model", "customers", "--idempotency-key", "k1"],
    );
    assert_eq!(other.exit, 1, "{other:?}");
    assert!(other.stderr.contains("MG-1314"), "{other:?}");
    assert!(!exists(&files, "code/models/customers.sql"));
}

#[test]
fn mg_req_1313_run_streams_its_events_with_a_key() {
    // Each write reaches the output at once, and is kept for the record.
    let mut out = Vec::new();
    let mut tee = Tee::new(&mut out, true);
    tee.write_all(b"{\"type\":\"run_started\"}\n").unwrap();
    tee.write_all(b"{\"type\":\"plan_ready\"}\n").unwrap();
    let copy = tee.copy;
    assert_eq!(out, copy);
    assert_eq!(out.iter().filter(|byte| **byte == b'\n').count(), 2);

    let files = orders();
    let keyed = run_on_duckdb(&files, &["run", "--json", "--idempotency-key", "s1"]);
    assert_eq!(keyed.exit, 0, "{keyed:?}");
    // The events were written as the run went: the output is the stored one, whole.
    let record = worked(&format!("idempotency/{}.json", sha256_hex(b"s1")));
    let stored: Value = serde_json::from_str(&text(&files, &record).unwrap()).unwrap();
    assert_eq!(stored["stdout"], keyed.stdout);
    assert_eq!(keyed.of("run_finished").len(), 1);
}

#[test]
fn mg_req_1313_run_replays_without_running() {
    let files = orders();
    let first = run_on_duckdb(&files, &["run", "--json", "--idempotency-key", "r1"]);
    assert_eq!(first.exit, 0, "{first:?}");
    let candidates = work("candidates");
    files.remove_dir_all(&candidates).unwrap();
    let second = run_on_duckdb(&files, &["run", "--json", "--idempotency-key", "r1"]);
    assert_eq!(second, first);
    assert!(!files.exists(&candidates).unwrap());
}

#[test]
fn mg_req_1313_key_expires_after_24_hours() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let args = ["new", "model", "orders", "--idempotency-key", "k2"];
    assert_eq!(mergus(&files, &args).exit, 0);
    let record = work(&format!("idempotency/{}.json", sha256_hex(b"k2")));
    let mut stored: Value = serde_json::from_slice(&files.read(&record).unwrap()).unwrap();
    let created = stored["created_unix_seconds"].as_i64().unwrap();
    stored["created_unix_seconds"] = Value::from(created - 24 * 3600 - 1);
    files.write(&record, stored.to_string().as_bytes()).unwrap();
    for end in ["sql", "model.yaml"] {
        let path = format!("code/models/orders.{end}");
        files.remove_file(&Path::new(ROOT).join(path)).unwrap();
    }

    // An expired key is a new key: the command runs again.
    assert_eq!(mergus(&files, &args).exit, 0);
    assert!(exists(&files, "code/models/orders.sql"));
}

#[test]
fn mg_req_1313_a_claim_that_cannot_be_written_names_its_file() {
    // A file is where the folder of the records goes.
    let files = project(&[("code/project.toml", PROJECT), (&worked("idempotency"), "")]);
    let args = ["new", "model", "orders", "--idempotency-key", "k1"];
    let stopped = mergus(&files, &args);
    assert_eq!(stopped.exit, 1, "{stopped:?}");
    assert!(stopped.stderr.contains("MG-1308"), "{stopped:?}");
    let lock = worked(&format!("idempotency/{}.lock", sha256_hex(b"k1")));
    assert!(stopped.stderr.contains(&lock), "{stopped:?}");
    assert!(!exists(&files, "code/models/orders.sql"));
}
