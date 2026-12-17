//! MG-REQ-1316: `mergus run status <run_id>` shows how a run goes, or waits for its end,
//! reading the ops directory without changing it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mergus_ops::{JournalLock, OpsSettings};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileLock, FileSystem, PortError,
};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

use super::super::run::orders;
use super::super::{Outcome, ROOT};
use super::{FileOps, run, run_seeded};

/// A run that is not in the ops directory, until a test writes it.
const OTHER: &str = "0af7651916cd43dd8448eb211c80319c";

/// The ops settings of the project at [`ROOT`].
fn settings() -> OpsSettings {
    OpsSettings::of_project(Path::new(ROOT), None)
}

/// Every path under the ops directory of `files`.
fn listing(files: &dyn FileSystem) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![settings().dir];
    while let Some(dir) = pending.pop() {
        for path in files.list_dir(&dir).unwrap_or_default() {
            pending.push(path.clone());
            found.push(path);
        }
    }
    found.sort();
    found
}

/// The one document `outcome` printed alone.
fn document(outcome: &Outcome) -> Value {
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(outcome.stdout.lines().count(), 1, "{outcome:?}");
    let document: Value = serde_json::from_str(&outcome.stdout).unwrap();
    assert_eq!(document["contract"], "mergus_run_status");
    assert_eq!(document["contract_version"], 1);
    document
}

/// Checks that `outcome`, a run with `--json`, stopped with `code` and exit code `exit`: its
/// output ends with the diagnostic and `run_finished`.
fn stopped(outcome: &Outcome, code: &str, exit: u8) {
    assert_eq!(outcome.exit, exit, "{outcome:?}");
    let events = outcome.events();
    assert_eq!(events[events.len() - 2]["code"], code, "{outcome:?}");
    assert_eq!(events.last().unwrap()["type"], "run_finished");
}

/// Writes the journal of `OTHER`: `run_started`, two steps started, one finished, and an
/// incomplete last line.
fn journal(files: &dyn FileSystem) {
    let event = |sequence: i64, kind: &str, extra: Value| {
        let mut event = json!({
            "contract": "mergus_events", "contract_version": 1, "type": kind, "run_id": OTHER,
            "sequence": sequence, "timestamp": format!("2026-11-22T23:15:1{sequence}.000Z"),
        });
        event
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        format!("{}\n", json!({"kind": "event", "data": event}))
    };
    let lines = [
        event(
            1,
            "run_started",
            json!({"command": "backfill", "environment": "prod"}),
        ),
        event(
            3,
            "step_started",
            json!({"step_id": "s2", "model": "orders"}),
        ),
        event(
            2,
            "step_started",
            json!({"step_id": "s1", "model": "customers"}),
        ),
        event(
            4,
            "step_started",
            json!({"step_id": "s3", "model": "daily"}),
        ),
        event(
            5,
            "step_finished",
            json!({"step_id": "s3", "model": "daily"}),
        ),
    ];
    let text = [lines.concat(), "{\"kind\":\"event\",\"da".to_owned()].concat();
    files
        .write(&settings().journal(OTHER), text.as_bytes())
        .unwrap();
}

#[test]
fn mg_req_1316_run_status_waits_until_end_or_timeout() {
    let files = orders();
    let ops = FileOps::new();
    let ran = run(&files, &["run", "--json"], &ops);
    assert_eq!(ran.exit, 0, "{ran:?}");
    let run_id = ran.events()[0]["run_id"].as_str().unwrap().to_owned();
    let before = listing(&files);
    // MG-REQ-1102.6 and MG-REQ-1106.1: the owner deleted its journal lock, and the report was
    // renamed from its temporary name.
    let dirs = [settings().journals(), settings().reports()];
    for path in before
        .iter()
        .filter(|path| dirs.iter().any(|dir| path.starts_with(dir)))
    {
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(
            !name.starts_with('.') && !name.ends_with(".lock"),
            "{before:?}"
        );
    }
    assert!(before.contains(&settings().report(&run_id)), "{before:?}");

    // MG-REQ-1316.5: an ended run, with its report; nothing is created.
    let ended = document(&run(&files, &["run", "status", &run_id, "--json"], &ops));
    assert_eq!(ended["status"], "succeeded");
    assert_eq!(ended["exit_code"], 0);
    assert_eq!(
        (&ended["command"], &ended["environment"]),
        (&json!("run"), &json!("prod"))
    );
    assert_eq!(ended["current_steps"], json!([]));
    assert_eq!(ended["timed_out"], false);
    let report = files.read(&settings().report(&run_id)).unwrap();
    assert_eq!(
        ended["report"],
        serde_json::from_slice::<Value>(&report).unwrap()
    );
    let human = run(&files, &["run", "--env", "prod", "status", &run_id], &ops);
    let expected = format!("Run: {run_id}\nStatus: succeeded\nExit code: 0\n");
    assert_eq!((human.exit, human.stdout.as_str()), (0, expected.as_str()));
    assert_eq!(listing(&files), before);

    command_line(&files, &ops);
    running(&files, &ops);
    released(&files);
    busy(&files);
}

/// MG-REQ-1316.1, .2 and .6: what the command line selects, and what it refuses.
fn command_line(files: &SimFileSystem, ops: &FileOps) {
    for args in [
        &["run", "status", OTHER, "--json"][..],
        &["run", "status", "nope", "--json"],
    ] {
        stopped(&run(files, args, ops), "MG-1316", 1);
    }
    // `run status` alone, `run sales status`, and `run status` with the value of an option of
    // `run`, are selections of `run`: options are not positional arguments.
    for args in [
        &["run", "status", "--json"][..],
        &["run", "sales", "status", "--json"],
        &["run", "status", "--max-parallel", "2", "--json"],
        &["run", "status", "--idempotency-key", "k", "--json"],
        &["run", "status", "--max-wall-time", "1h", "--json"],
    ] {
        let outcome = run_seeded(files, args, ops, 9);
        assert_eq!(outcome.events()[0]["command"], "run", "{outcome:?}");
    }
    for args in [
        &["run", "status", OTHER, "--timeout", "5m", "--json"][..],
        &[
            "run",
            "status",
            OTHER,
            "--wait",
            "--timeout",
            "5x",
            "--json",
        ],
    ] {
        let outcome = run(files, args, ops);
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        assert_eq!(outcome.events()[0]["code"], "MG-1301", "{outcome:?}");
    }
    stopped(
        &run(
            files,
            &["run", "status", OTHER, "--env", "qa", "--json"],
            ops,
        ),
        "MG-1201",
        1,
    );
}

/// MG-REQ-1316.4 to .6: a run whose journal lock is held is `running`, with its current
/// steps; `--wait` returns at the timeout, and Ctrl-C ends the wait with exit code 7.
fn running(files: &SimFileSystem, ops: &FileOps) {
    let lock = JournalLock::take(files, &settings(), OTHER)
        .unwrap()
        .unwrap();
    journal(files);
    let args = ["run", "status", OTHER, "--json"];
    let now = document(&run(files, &args, ops));
    assert_eq!(now["status"], "running");
    assert_eq!(now["command"], "backfill");
    assert!(
        now.get("exit_code").is_none() && now.get("report").is_none(),
        "{now}"
    );
    let steps: Vec<&str> = now["current_steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["step_id"].as_str().unwrap())
        .collect();
    assert_eq!(steps, ["s1", "s2"]);
    assert_eq!(now["current_steps"][0]["model"], "customers");
    assert_eq!(now["timed_out"], false);

    waited(files, ops);
    drop(lock);
    // The lock is free and the journal has no `run_finished`: the run crashed.
    let crashed = document(&run(files, &args, ops));
    assert_eq!(crashed["status"], "crashed");
    assert!(crashed.get("exit_code").is_none(), "{crashed}");
    assert_eq!(crashed["current_steps"], json!([]));
}

/// MG-REQ-1316.6: while the run is running, `--wait` returns at its timeout, and Ctrl-C ends
/// the wait with exit code 7.
fn waited(files: &SimFileSystem, ops: &FileOps) {
    let waited = run(
        files,
        &["run", "status", OTHER, "--wait", "--timeout", "3s"],
        ops,
    );
    let expected = format!(
        "Run: {OTHER}\nStatus: running\nStep: customers (s1)\nStep: orders (s2)\nTimed out\n"
    );
    assert_eq!(
        (waited.exit, waited.stdout.as_str()),
        (0, expected.as_str())
    );
    let timed_out = run(files, &["run", "status", OTHER, "--wait", "--json"], ops);
    assert_eq!(document(&timed_out)["timed_out"], true);

    let random = mergus_sim::SimRandom::new(7);
    let cancelled = super::super::Setup {
        files,
        cwd: ROOT,
        args: &["run", "status", OTHER, "--wait"],
        vars: &[],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_cancelled(ops);
    assert_eq!(cancelled.exit, 7, "{cancelled:?}");
}

/// A file system whose journal lock of `OTHER` is held until it is tested `release_at` times.
struct Releasing<'a> {
    files: &'a SimFileSystem,
    held: Mutex<Option<FileLock>>,
    tested: AtomicUsize,
    release_at: usize,
}

impl FileSystem for Releasing<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.files.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write(path, contents)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_file(path)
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
        self.files.lock(path)
    }
    fn lock_existing(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        if self.tested.fetch_add(1, Ordering::SeqCst) + 1 == self.release_at {
            self.held.lock().unwrap().take();
        }
        self.files.lock_existing(path)
    }
}

/// MG-REQ-1316.6: `--wait` returns as soon as the journal lock is free.
fn released(files: &SimFileSystem) {
    let held = files.lock(&settings().journal_lock(OTHER)).unwrap();
    let releasing = Releasing {
        files,
        held: Mutex::new(held),
        tested: AtomicUsize::new(0),
        release_at: 4,
    };
    let args = ["run", "status", OTHER, "--wait", "--json"];
    let ended = document(&run(&releasing, &args, &FileOps::new()));
    assert_eq!(
        (&ended["status"], &ended["timed_out"]),
        (&json!("crashed"), &json!(false))
    );
    assert_eq!(releasing.tested.load(Ordering::SeqCst), 4);
}

/// An ops database another process holds.
struct Busy;

impl Database for Busy {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Conflict(format!("{location:?}")))
    }
}

/// MG-REQ-1316.3: a run known only to a busy `ops.duckdb` stops with `MG-1319`, exit code 3,
/// with or without `--wait`.
fn busy(files: &SimFileSystem) {
    let id = "1bf92f3577b34da6a3ce929d0e0e4736";
    files.write(&settings().database(), b"held").unwrap();
    stopped(
        &run(files, &["run", "status", id, "--json"], &Busy),
        "MG-1319",
        3,
    );
    let args = ["run", "status", id, "--wait", "--timeout", "3s", "--json"];
    stopped(&run(files, &args, &Busy), "MG-1319", 3);
}
