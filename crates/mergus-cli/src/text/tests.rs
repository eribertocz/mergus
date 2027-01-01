//! What a person reads of what a command made.

use std::path::PathBuf;

use mergus_runtime::Outcome;
use serde_json::{Value, json};

use mergus_contracts::generated::mergus_events_v1::{Location, Planned, Step, TriedExample};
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
fn mg_req_0390_2_a_rename_says_what_changes_and_that_it_ended() {
    let told = |renamed| {
        text(&Outcome::TableRenamed {
            lines: vec![Text::verbatim("one")],
            renamed,
        })
    };
    assert_eq!(told(None), "one\n");
    let names = ("raw.orders".to_owned(), "raw.sold".to_owned());
    let done = told(Some(names));
    assert!(
        done.starts_with("one\n") && done.contains("`raw.sold`"),
        "{done}"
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
        "run: 2 computed, 1 skipped; nothing was published, the results are kept for the next \
         run\n"
    );
}

/// A run that computed nothing says that it wrote nothing.
#[test]
fn mg_req_0757_4_a_run_that_changed_nothing_says_so() {
    let ran = Outcome::Ran {
        computed: 0,
        skipped: 3,
        manifest_id: None,
    };
    assert_eq!(
        text(&ran),
        "run: 0 computed, 3 skipped; nothing changed, nothing was written\n"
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

#[test]
fn mg_req_0535_5_a_move_says_what_it_kept_and_a_trial_does_not() {
    let moved = |kept: Option<Vec<String>>| {
        let lines = vec![Text::verbatim("2 tables".to_owned())];
        text(&Outcome::CatalogMoved { lines, kept })
    };
    assert_eq!(moved(None), "2 tables\n");
    let told = moved(Some(vec!["old.sqlite".to_owned()]));
    let lines: Vec<&str> = told.lines().collect();
    assert_eq!(lines.len(), 3, "{told}");
    assert!(lines[1].starts_with("The former one is kept as old.sqlite."));
    assert!(lines[2].starts_with("The project uses the new catalog."));
}

#[test]
fn mg_req_0755_3_a_table_says_which_inputs_are_older() {
    let older = json!([{"table": "raw.stock", "loaded_at": "2026-12-26T06:00:00.000Z"}]);
    let status = json!({
        "contract": "mergus_status", "checked_at": "2026-12-28T07:00:00.000Z",
        "tables": [
            {"name": "gold.a", "state": "healthy", "reasons": [], "older_inputs": older},
            {"name": "gold.total", "state": "healthy", "reasons": []},
        ],
    });
    assert_eq!(
        of_document(&status),
        "gold.a      healthy  `raw.stock` is of 2026-12-26\ngold.total  healthy\n"
    );
    let lineage = json!({
        "contract": "mergus_lineage", "direction": "upstream", "root": "gold.a", "edges": [],
        "nodes": [{"id": "gold.a", "version": {"data_version": "9"}, "older_inputs": older}],
    });
    assert_eq!(
        of_document(&lineage),
        "gold.a  data_version 9  `raw.stock` is of 2026-12-26\n"
    );
}

#[test]
fn mg_req_0754_3_the_status_names_what_raw_lacks() {
    let missing = |since: &str, code: Option<&str>| {
        let mut missing = json!({"table": "raw.stock", "failing_since": since});
        if let Some(code) = code {
            missing["code"] = json!(code);
        }
        missing
    };
    let status = json!({
        "contract": "mergus_status", "checked_at": "2026-12-28T07:00:00.000Z", "tables": [],
        "raw_completed_at": "2026-12-25T06:00:00.000Z",
        "missing_tables": [
            missing("2026-12-28T06:00:00.000Z", None),
            missing("2026-12-27T07:00:00.000Z", None),
            missing("2026-12-26T06:59:59.000Z", Some("MG-0408")),
        ],
    });
    assert_eq!(
        of_document(&status),
        "raw is not complete: `raw.stock` fails since today\n\
         raw is not complete: `raw.stock` has failed for 1 day\n\
         raw is not complete: `raw.stock` has failed for 2 days (MG-0408)\n\
         the reports show the data of 2026-12-25\n"
    );
    // The date is told only beside a table that is missing, and only when raw was complete once.
    let mut whole = status.clone();
    whole["missing_tables"] = json!([]);
    assert_eq!(of_document(&whole), "");
    let mut never = status;
    never["raw_completed_at"] = Value::Null;
    never["missing_tables"] = json!([missing("2026-12-28T06:00:00.000Z", None)]);
    assert_eq!(
        of_document(&never),
        "raw is not complete: `raw.stock` fails since today\n"
    );
}

#[test]
fn mg_req_0757_4_plan_and_why_say_that_nothing_changed() {
    let why = json!({"contract": "mergus_why", "model": "orders", "decision": "skipped"});
    assert_eq!(
        of_document(&why),
        "model: orders\ndecision: skipped\nnothing changed: its result is that of its inputs and \
         its code\n"
    );
    let plan = Planned {
        plan_id: "p".to_owned(),
        file: "p.json".to_owned(),
        impacts: Vec::new(),
        numbered: Vec::new(),
        raw_off: Vec::new(),
        raw_retention: None,
    };
    let step = |action: &str| Step {
        model: "gold.a".to_owned(),
        action: action.to_owned(),
        reason: "r".to_owned(),
        lineage: None,
        lineage_cause: None,
    };
    let last = |steps: &[Step]| super::plan::steps(&plan, steps).pop().unwrap().to_string();
    let unchanged = "nothing changed: no model is to be computed";
    assert_eq!(last(&[step("skip"), step("skip")]), unchanged);
    assert_eq!(last(&[step("compute"), step("skip")]), "skip gold.a (r)");
    assert_eq!(last(&[]), "plan p: p.json");
}

#[test]
fn mg_req_0609_5_a_draft_says_whether_it_was_written() {
    let told = |lines: &[&'static str], written| {
        let lines = lines.iter().map(|it| Text::verbatim(*it)).collect();
        text(&Outcome::Declared { lines, written })
    };
    assert_eq!(told(&["one"], false), "one\n");
    let written = told(&["one"], true);
    assert!(
        written.starts_with("one\n") && written.len() > 5,
        "{written}"
    );
    let nothing = told(&[], false);
    assert!(
        !nothing.trim().is_empty() && !written.contains(&nothing),
        "{nothing}"
    );
}

#[test]
fn mg_req_0660_1_each_example_says_whether_it_is_met() {
    let example = |name: &str, met| TriedExample {
        model: "gold.total".to_owned(),
        name: name.to_owned(),
        met,
        location: Location {
            file: "total.model.yaml".to_owned(),
            line: 3,
            column: None,
        },
        missing: Vec::new(),
        extra: Vec::new(),
    };
    let examples = [
        example("one", true),
        example("two", false),
        example("three", false),
    ];
    let told = shown(&super::listing::examples(&examples), Language::English);
    let lines: Vec<&str> = told.lines().collect();
    assert_eq!(lines.len(), 4, "{told}");
    assert!(
        lines[0].contains("one") && lines[1].contains("two"),
        "{told}"
    );
    assert_ne!(lines[0].replace("one", "two"), lines[1]);
    assert!(lines[3].contains('1') && lines[3].contains('3'), "{told}");
}
