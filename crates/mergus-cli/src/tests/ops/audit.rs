//! MG-REQ-1054, MG-REQ-1055: the hash-chained audit log of `run` and `backfill`, and
//! `mergus audit verify`.

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_security::{FIRST_PREVIOUS, line_hash};
use mergus_sim::SimFileSystem;
use serde_json::Value;

mod manifests;

use super::{FileOps, run_full};
use crate::tests::run::orders;
use crate::tests::{Outcome, ROOT, mergus};

/// The host name of the simulated machine (MG-REQ-1055.1).
const HOST: &str = mergus_sim::SimEnvironment::DEFAULT_HOST_NAME;

/// The audit log of the project at [`ROOT`].
fn audit_path() -> PathBuf {
    Path::new(ROOT).join(".mergus/ops/audit.jsonl")
}

/// The lines of the audit log, `None` when it does not exist.
fn audit_lines(files: &dyn FileSystem) -> Option<Vec<String>> {
    let bytes = files.read(&audit_path()).ok()?;
    let text = String::from_utf8(bytes).unwrap();
    Some(text.lines().map(str::to_owned).collect())
}

/// Runs `mergus <args>` on `files` with a real ops database and DuckDB, drawing the run id
/// from `seed`.
fn command(files: &dyn FileSystem, args: &[&str], seed: u64) -> Outcome {
    let ops = FileOps::new();
    let database = mergus_ports::real::RealDatabase::new(Path::new("/nonexistent"));
    run_full(files, args, (&ops, &database), seed)
}

/// The `run_id` of the events of `outcome`.
fn run_id(outcome: &Outcome) -> String {
    outcome.events()[0]["run_id"].as_str().unwrap().to_owned()
}

#[test]
fn mg_req_1055_sensitive_actions_journaled() {
    let files = orders();
    let run = command(&files, &["run", "--json"], 7);
    assert_eq!(run.exit, 0, "{run:?}");
    let backfill = command(
        &files,
        &["backfill", "stg_orders", "--from", "2026-01-01", "--json"],
        8,
    );
    assert_eq!(backfill.exit, 1, "{backfill:?}");
    // A command that is not audited appends nothing.
    assert_eq!(mergus(&files, &["validate", "--json"]).exit, 0);

    let lines = audit_lines(&files).expect("the audit log exists");
    assert_eq!(lines.len(), 2, "{lines:?}");
    let entries: Vec<Value> = lines
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for (entry, (action, outcome, code)) in entries
        .iter()
        .zip([("run", &run, 0), ("backfill", &backfill, 1)])
    {
        assert_eq!(entry["action"], action, "{entry}");
        assert_eq!(entry["run_id"], run_id(outcome).as_str(), "{entry}");
        assert_eq!(entry["environment"], "prod", "{entry}");
        assert_eq!(entry["host"], HOST, "{entry}");
        assert_eq!(entry["exit_code"], code, "{entry}");
        assert!(
            entry["time"].as_str().unwrap().ends_with('Z'),
            "RFC 3339 in UTC: {entry}"
        );
        assert!(entry.get("identity").is_none(), "no identity before 0.11");
        assert_eq!(entry["actor"], trusted_actor(), "{entry}");
    }
    assert_eq!(entries[0]["sequence"], 1);
    assert_eq!(entries[0]["previous"], FIRST_PREVIOUS);
    assert_eq!(entries[1]["sequence"], 2);
    assert_eq!(entries[1]["previous"], line_hash(&lines[0]).as_str());
    // Each line is the canonical JSON of its entry.
    for (line, entry) in lines.iter().zip(&entries) {
        assert_eq!(*line, mergus_contracts::canonical_json(entry));
    }
}

/// The actor of MG-REQ-1108.1 on the simulated machine: the account it reports.
fn trusted_actor() -> Value {
    serde_json::json!({"id": mergus_sim::SimEnvironment::DEFAULT_ACCOUNT, "kind": "person"})
}

#[test]
fn mg_req_1107_audit_records_trusted_actor() {
    let files = orders();
    let ops = FileOps::new();
    let database = mergus_ports::real::RealDatabase::new(Path::new("/nonexistent"));
    let random = mergus_sim::SimRandom::new(7);
    let outcome = crate::tests::Setup {
        files: &files,
        cwd: ROOT,
        args: &["run", "--json"],
        vars: &[
            ("PATH", "/usr/bin"),
            ("MERGUS_ACTOR", "{\"id\":\"eve\",\"kind\":\"person\"}"),
        ],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_with_ops_and_database(&ops, &database);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    for event in outcome.events() {
        assert_eq!(event["actor"], trusted_actor(), "{event}");
    }
    let lines = audit_lines(&files).unwrap();
    let entry: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(
        entry["actor"],
        trusted_actor(),
        "the variable is not trusted"
    );
    assert!(!lines[0].contains("eve"), "{}", lines[0]);
}

/// Writes the audit log `lines`, each followed by a line feed.
fn write_audit(files: &dyn FileSystem, lines: &[&str]) {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    files.write(&audit_path(), text.as_bytes()).unwrap();
}

/// The codes and messages of the `diagnostic` events of `outcome`.
pub(super) fn findings(outcome: &Outcome) -> Vec<(String, String)> {
    outcome
        .of("diagnostic")
        .iter()
        .map(|event| {
            (
                event["code"].as_str().unwrap().to_owned(),
                event["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn mg_req_1054_audit_verify_detects_tampering() {
    let files = orders();
    for seed in [7, 8, 9] {
        assert_eq!(command(&files, &["run", "--json"], seed).exit, 0);
    }
    let lines = audit_lines(&files).unwrap();
    let original: Vec<&str> = lines.iter().map(String::as_str).collect();

    let clean = mergus(&files, &["audit", "verify"]);
    assert_eq!(clean.exit, 0, "{clean:?}");
    assert_eq!(
        clean.stdout,
        "audit: 3 entries\nmanifests prod: 0 manifests\n"
    );
    let json = mergus(&files, &["audit", "verify", "--json"]);
    let kinds: Vec<Value> = json.events().iter().map(|e| e["type"].clone()).collect();
    assert_eq!(kinds, ["run_started", "run_finished"], "{json:?}");
    assert_eq!(
        audit_lines(&files).unwrap(),
        lines,
        "audit verify writes nothing"
    );

    audit_detects_tampering(&files, &original);

    // A missing audit log is an empty chain.
    files.remove_file(&audit_path()).unwrap();
    let empty = mergus(&files, &["audit", "verify"]);
    assert_eq!(empty.exit, 0, "{empty:?}");
    assert_eq!(
        empty.stdout,
        "audit: 0 entries\nmanifests prod: 0 manifests\n"
    );

    write_audit(&files, &original);
    manifests::detect_tampering(&files);
}

/// The part of MG-REQ-1054 about the audit log, whose untouched lines are `original`.
fn audit_detects_tampering(files: &SimFileSystem, original: &[&str]) {
    // An edit of line 1 breaks the link of line 2.
    let edited = original[0].replace("\"exit_code\":0", "\"exit_code\":1");
    write_audit(files, &[&edited, original[1], original[2]]);
    let outcome = mergus(files, &["audit", "verify", "--json"]);
    assert_eq!(outcome.exit, 6, "{outcome:?}");
    let found = findings(&outcome);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "MG-1015");
    assert!(found[0].1.contains("line 2"), "{found:?}");
    assert_eq!(outcome.of("diagnostic")[0]["location"]["line"], 2);

    // A deletion of line 1, then a reordering: every finding is reported.
    write_audit(files, &[original[1], original[2]]);
    let deleted = findings(&mergus(files, &["audit", "verify", "--json"]));
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert!(deleted[0].1.contains("line 1"), "{deleted:?}");
    write_audit(files, &[original[1], original[0], original[2]]);
    let reordered = findings(&mergus(files, &["audit", "verify", "--json"]));
    assert_eq!(reordered.len(), 3, "{reordered:?}");
    assert!(reordered.iter().all(|(code, _)| code == "MG-1015"));

    // A line that is not JSON.
    write_audit(files, &[original[0], "{not json", original[2]]);
    let broken = findings(&mergus(files, &["audit", "verify", "--json"]));
    assert_eq!(broken.len(), 2, "{broken:?}");
}
