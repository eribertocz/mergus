//! What a person reads of what a command made.

use std::path::PathBuf;

use mergus_contracts::generated::mergus_events_v1::DeclaredParameter;
use mergus_runtime::Outcome;
use serde_json::{Value, json};

use mergus_contracts::{Language, Text};

use super::shown;

/// The text of `outcome`, whatever the command.
fn text(outcome: &Outcome) -> String {
    super::of_outcome(None, outcome, Language::English)
}

/// The text of `document`.
fn of_document(document: &Value) -> String {
    shown(&super::of_document(document), Language::English)
}

/// What removing Python means for `models` models.
fn removed(models: i64) -> String {
    let removed: Vec<Text> = super::removed(models).into_iter().collect();
    shown(&removed, Language::English)
}

#[test]
fn mg_req_1553_4_the_state_says_what_it_went_through() {
    let migrated = |backup: Option<&str>, changed: &[&str]| {
        text(&Outcome::StateMigrated {
            from: 1,
            to: 2,
            backup: backup.map(PathBuf::from),
            changed: changed.iter().map(|&path| path.to_owned()).collect(),
        })
    };
    assert_eq!(
        migrated(None, &[]),
        "The state is at state version 2: nothing to change.\n"
    );
    assert_eq!(
        migrated(Some("/b"), &["ops", "gold"]),
        "The state went from state version 1 to 2; its backup is in /b.\n  ops\n  gold\n"
    );
    assert_eq!(
        migrated(None, &["ops"]),
        "The state would go from state version 1 to 2, changing:\n  ops\n"
    );
}

#[test]
fn mg_req_1554_the_project_says_which_files_change() {
    let migrated = |changed: &[&str], dry_run| {
        text(&Outcome::ProjectMigrated {
            changed: changed.iter().map(|&path| path.to_owned()).collect(),
            left: Vec::new(),
            dry_run,
        })
    };
    assert_eq!(
        migrated(&[], false),
        "The project's files hold no deprecated form: nothing to change.\n"
    );
    let one = ["project.toml"];
    assert_eq!(
        migrated(&one, true),
        "The project's files would change:\n  project.toml\n"
    );
    assert_eq!(
        migrated(&one, false),
        "The project's files changed:\n  project.toml\n"
    );
}

#[test]
fn mg_req_1054_5_whole_chains_say_their_lengths() {
    let whole = |entries, manifests| {
        text(&Outcome::ChainsWhole {
            entries,
            environment: "prod".to_owned(),
            manifests,
        })
    };
    assert_eq!(whole(1, 1), "audit: 1 entry\nmanifests prod: 1 manifest\n");
    assert_eq!(
        whole(2, 0),
        "audit: 2 entries\nmanifests prod: 0 manifests\n"
    );
}

#[test]
fn mg_req_1551_3_a_whole_copy_says_so() {
    let directory = PathBuf::from("/copy");
    assert_eq!(
        text(&Outcome::BackupWhole { directory }),
        "The copy in /copy is complete and can be read.\n"
    );
}

#[test]
fn mg_req_0683_3_removing_python_says_which_models_need_it() {
    assert_eq!(removed(0), "");
    assert!(removed(1).starts_with("1 model has a Polars step: "));
    assert!(removed(2).starts_with("2 models have a Polars step: "));
}

#[test]
fn mg_req_1226_4_a_rollback_says_what_it_did_or_would_do() {
    let rollback = |dry_run: bool| {
        of_document(&json!({
            "contract": "mergus_rollback", "environment": "prod", "dry_run": dry_run,
            "withdrawn_manifest_id": "b", "manifest_id": "a", "published_at": "then",
        }))
    };
    assert_eq!(
        rollback(false),
        "rollback: `prod` withdrew the manifest b and points to the manifest a, published at \
         then\n"
    );
    assert_eq!(
        rollback(true),
        "rollback: `prod` would withdraw the manifest b and point to the manifest a, published \
         at then; nothing was changed\n"
    );
}

#[test]
fn mg_req_1316_4_a_run_says_its_state() {
    let run = |timed_out: bool| {
        of_document(&json!({
            "contract": "mergus_run_status", "run_id": "r", "status": "running",
            "current_steps": [{"model": "gold.a", "step_id": "s1"}], "exit_code": 7,
            "timed_out": timed_out,
        }))
    };
    let lines = "Run: r\nStatus: running\nStep: gold.a (s1)\nExit code: 7\n";
    assert_eq!(run(false), lines);
    assert_eq!(run(true), format!("{lines}Timed out\n"));
}

#[test]
fn mg_req_1122_5_a_tree_starts_at_its_root() {
    let tree = |direction: &str, root: &str, edges: Value| {
        of_document(&json!({
            "contract": "mergus_lineage", "direction": direction, "root": root,
            "nodes": [{"id": "a", "note": "seed"}], "edges": edges,
        }))
    };
    let edge = json!([{"from": "a", "to": "b"}]);
    assert_eq!(tree("upstream", "b", edge.clone()), "b\n  a  (seed)\n");
    assert_eq!(tree("downstream", "a", edge), "a  (seed)\n  b\n");
    // A node on its own path is shown and not followed again.
    let round = json!([{"from": "a", "to": "b"}, {"from": "b", "to": "a"}]);
    assert_eq!(tree("downstream", "b", round), "b\n  a  (seed)\n    b\n");
}

#[test]
fn mg_req_0750_1_a_schedule_says_whether_it_runs_and_is_paused() {
    let first = |running: bool, paused: bool| {
        let lines = of_document(&json!({
            "contract": "mergus_schedule", "scheduler_running": running, "paused": paused,
            "paused_reason": "work", "failed_runs": 0,
        }));
        lines.lines().take(2).collect::<Vec<_>>().join("|")
    };
    assert_eq!(first(true, true), "scheduler: running|paused: work");
    assert_eq!(first(false, false), "scheduler: not running|paused: no");
}

#[test]
fn mg_req_1123_5_an_audit_names_the_test_and_the_table_once() {
    let lines = of_document(&json!({
        "contract": "mergus_audit_at", "manifest_id": "m", "published_at": "then",
        "table": "gold.a", "entry": {"physical": "p"}, "retained": true,
        "quality": [{"test": "unique", "table": "gold.a", "status": "passed"}],
        "loads": [{"table": "raw.a", "rows": 3}],
    }));
    assert!(lines.contains("\ntest unique  status passed\n"), "{lines}");
    assert!(lines.contains("\nload raw.a  rows 3\n"), "{lines}");
}

#[test]
fn mg_req_1221_a_test_says_its_status_on_each_side() {
    let line = super::diff::test(&json!({
        "model": "gold.a", "test": "unique", "from_status": "passed", "to_status": "failed",
    }));
    assert_eq!(line, "gold.a  unique  passed -> failed");
}

#[test]
fn mg_req_0740_3_a_decision_says_only_the_facts_it_has() {
    let bare = json!({"contract": "mergus_why", "model": "orders"});
    assert_eq!(of_document(&bare), "model: orders\ndecision: none\n");
    let whole = json!({
        "contract": "mergus_why", "model": "orders", "decision": "skip", "run_id": "r",
        "reasons": ["not_due", "held"], "changed_inputs": [], "error_code": "MG-0601",
        "held_by": "r0", "due_at": "then", "fresh": "1h", "age_seconds": 60,
        "data_as_of": "before",
        "sources": [
            {"source": "erp", "table": "orders", "loaded_at": "noon", "watermark_after": "7"},
            {"source": "crm", "table": "shops"},
        ],
    });
    assert_eq!(
        of_document(&whole),
        "model: orders\ndecision: skip\nrun: r\nreasons: not_due, held\nchanged inputs: none\n\
         error: MG-0601\nheld by: r0\ndue at: then\nfresh: 1h\nage: 60s\ndata as of: before\n\
         source erp.orders: loaded at noon, watermark after 7\n\
         source crm.shops: loaded at never, watermark after none\n"
    );
}

#[test]
fn mg_req_0698_a_parameter_says_its_value_and_its_readers() {
    let declared = |value: Option<&str>, read_by: &[&str]| -> DeclaredParameter {
        serde_json::from_value(json!({
            "name": "min", "type": "BIGINT", "value": value, "origin": "project.toml",
            "description": "the least", "read_by": read_by,
        }))
        .unwrap()
    };
    assert_eq!(
        shown(
            &super::listing::parameters(&[declared(Some("1"), &["a", "b"]), declared(None, &[])]),
            Language::English
        ),
        "min BIGINT = 1 (project.toml); read by a, b\n\
         min BIGINT: the least (project.toml); read by no model\n"
    );
}

#[test]
fn mg_req_0719_3_a_run_says_what_it_computed_and_published() {
    let ran = |manifest: Option<&str>| {
        text(&Outcome::Ran {
            computed: 2,
            skipped: 1,
            manifest_id: manifest.map(str::to_owned),
        })
    };
    assert_eq!(
        ran(Some("m")),
        "run: 2 computed, 1 skipped; published the manifest m\n"
    );
    assert_eq!(
        ran(None),
        "run: 2 computed, 1 skipped; nothing was published, the results stay as candidates in \
         work\n"
    );
}

#[test]
fn mg_req_1222_4_a_promotion_says_what_prod_points_to() {
    let promoted = |manifest: Option<&str>| {
        text(&Outcome::Promoted {
            environment: "staging".to_owned(),
            source_manifest_id: "s".to_owned(),
            manifest_id: manifest.map(str::to_owned),
            tables: 3,
        })
    };
    assert_eq!(
        promoted(Some("m")),
        "promote: the `staging` manifest s is now the `prod` manifest m, pointing to 3 tables\n"
    );
    assert_eq!(
        promoted(None),
        "promote: `prod` would point to the 3 tables of the `staging` manifest s; nothing was \
         changed\n"
    );
}

#[test]
fn mg_req_0750_2_a_changed_schedule_says_its_state_after_what_was_wrong() {
    let changed = |paused: bool, warning: Option<&str>| {
        text(&Outcome::ScheduleChanged {
            environment: "prod".to_owned(),
            paused,
            warning: warning.map(Text::verbatim),
        })
    };
    assert_eq!(changed(true, None), "the schedule of `prod` is paused\n");
    assert_eq!(
        changed(false, Some("odd")),
        "odd\nthe schedule of `prod` is resumed\n"
    );
}
