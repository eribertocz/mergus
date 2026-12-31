//! MG-REQ-1307: `promote --to prod` and `rollback` show what will change and ask the user to
//! type the environment name; without a terminal they require `--yes`.

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::CancelToken;
use serde_json::Value;

use super::super::super::Outcome;
use super::super::super::ops::FileOps;
use super::super::write;
use super::{PROMOTE, World, change_big_orders};

/// The arguments of the rollback of `prod`, without `--yes`.
const ROLLBACK: [&str; 2] = ["rollback", "prod"];

/// The run report that `ops` has of the run of `outcome`, a run with `--json`.
fn report(ops: &FileOps, outcome: &Outcome) -> Value {
    let run_id = outcome.events()[0]["run_id"].as_str().unwrap().to_owned();
    ops.report(&run_id).unwrap()
}

/// Checks that `outcome` stopped with `code`, exit code 1, and changed nothing of `prod`,
/// still at `current`.
fn refused(world: &World, outcome: &Outcome, code: &str, current: &MergusManifest) {
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let printed = [outcome.stdout.as_str(), &outcome.stderr].concat();
    assert!(printed.contains(code), "{outcome:?}");
    assert_eq!(world.manifest("prod"), *current);
}

#[test]
fn mg_req_1307_irreversible_actions_confirm() {
    let Some(world) = World::new("confirm") else {
        return;
    };
    world.ran(7, &["run", "--json"]);
    promote(&world);
    let first = world.manifest("prod");
    world.changed("prod", 2, 9);
    let second = world.manifest("prod");
    without_terminal(&world, &second);
    asked(&world, &first, &second);
    keyed(&world);
}

/// MG-REQ-1307.4 and .6: without a terminal, or with `--json`, the command requires `--yes`;
/// the refusal is a failed run, with its journal and report. `--dry-run` asks nothing.
fn without_terminal(world: &World, current: &MergusManifest) {
    let ops = FileOps::new();
    let args = ["rollback", "prod", "--json"];
    let json = world.recorded(10, &args, (None, false), CancelToken::new(), &ops);
    let events = json.events();
    assert_eq!(json.exit, 1, "{json:?}");
    let diagnostic = &events[events.len() - 2];
    assert_eq!(diagnostic["code"], "MG-1317");
    let next: Vec<&str> = diagnostic["next"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect();
    assert_eq!(next, ["mergus", "rollback", "prod", "--json", "--yes"]);
    let hint = diagnostic["hint"].as_str().unwrap();
    for part in ["cannot be undone", "asks its user", "--yes"] {
        assert!(hint.contains(part), "{hint}");
    }
    assert_eq!(events.last().unwrap()["type"], "run_finished");
    assert_eq!(world.manifest("prod"), *current);
    let report = report(&ops, &json);
    assert_eq!(report["status"], "failed");
    assert_eq!(report["error_code"], "MG-1317");

    refused(world, &world.run(11, &ROLLBACK), "MG-1317", current);
    // Standard input is a terminal, standard error is not: it does not ask.
    let input = (Some("prod\n"), false);
    let mut piped = world.on(12, &ROLLBACK, input, CancelToken::new());
    refused(world, &piped, "MG-1317", current);
    // `--json` on a terminal: it does not ask either.
    let args = ["rollback", "prod", "--json"];
    piped = world.typed(13, &args, Some("prod\n"), CancelToken::new());
    refused(world, &piped, "MG-1317", current);
    assert!(!piped.stderr.contains("Type prod"), "{piped:?}");
    let dry = world.ran(14, &["rollback", "prod", "--dry-run"]);
    assert!(!dry.stderr.contains("Type prod"), "{dry:?}");
    assert_eq!(world.manifest("prod"), *current);
}

/// MG-REQ-1307.2 and .3: on a terminal, the command shows what will change and asks; any
/// answer but the environment name, and Ctrl-C, change nothing.
fn asked(world: &World, first: &MergusManifest, second: &MergusManifest) {
    for (seed, typed) in [(20, "staging\n"), (21, "\n"), (22, ""), (23, "prod \n")] {
        let outcome = on_terminal(world, seed, typed);
        refused(world, &outcome, "MG-1318", second);
        assert!(
            outcome.stderr.contains("Type prod to continue: "),
            "{outcome:?}"
        );
    }
    let cancel = CancelToken::new();
    cancel.cancel();
    let cancelled = world.typed(24, &ROLLBACK, Some("prod\n"), cancel);
    assert_eq!(cancelled.exit, 7, "{cancelled:?}");
    assert_eq!(world.manifest("prod"), *second);

    let confirmed = on_terminal(world, 25, "prod\n");
    assert_eq!(confirmed.exit, 0, "{confirmed:?}");
    let expected = format!(
        "Environment: prod\nCurrent manifest: {} (published {})\nBack to: {} (published {})\n\
         Type prod to continue: ",
        second.manifest_id, second.published_at, first.manifest_id, first.published_at
    );
    assert!(confirmed.stderr.starts_with(&expected), "{confirmed:?}");
    assert_eq!(world.manifest("prod"), *first);
}

/// The rollback of `prod` on a terminal where the user types `typed`.
fn on_terminal(world: &World, seed: u64, typed: &str) -> Outcome {
    world.typed(seed, &ROLLBACK, Some(typed), CancelToken::new())
}

/// MG-REQ-1307.5 and MG-REQ-1313.3: a refused call keeps no result under its key, and
/// `--yes` is not compared.
fn keyed(world: &World) {
    world.changed("prod", 1, 30);
    let current = world.manifest("prod");
    let key = ["rollback", "prod", "--idempotency-key", "r1"];
    refused(world, &world.run(31, &key), "MG-1317", &current);
    let with_yes = [&key[..], &["--yes"]].concat();
    let rolled = world.ran(32, &with_yes);
    let back = world.manifest("prod");
    assert_ne!(back, current);
    // The same key without `--yes`: the result kept, and no new effect.
    assert_eq!(world.run(33, &key), rolled);
    assert_eq!(world.manifest("prod"), back);
}

/// MG-REQ-1307.2: `promote --to prod` shows its source, its tables and whether it is
/// instant, then promotes once the user types `prod`.
fn promote(world: &World) {
    world.changed("staging", 3, 8);
    let staging = world.manifest("staging");
    let prod = world.manifest("prod");
    let args = &PROMOTE[..4];
    let refused_promotion = world.typed(41, args, Some("staging\n"), CancelToken::new());
    refused(world, &refused_promotion, "MG-1318", &prod);
    let promoted = world.typed(42, args, Some("prod\n"), CancelToken::new());
    assert_eq!(promoted.exit, 0, "{promoted:?}");
    let expected = format!(
        "Environment: prod\nCurrent manifest: {} (published {})\nSource: staging {}\n\
         Tables: {}\n",
        prod.manifest_id,
        prod.published_at,
        staging.manifest_id,
        staging.tables.len()
    );
    assert!(promoted.stderr.contains(&expected), "{promoted:?}");
    let kind = [
        "Instant: prod did not move\n",
        "models run before publication\n",
    ];
    assert!(
        kind.iter().any(|kind| promoted.stderr.contains(kind)),
        "{promoted:?}"
    );
    assert!(
        promoted.stderr.contains("Type prod to continue: "),
        "{promoted:?}"
    );
    assert_ne!(world.manifest("prod"), prod);
}

#[test]
fn mg_req_1307_2_a_promotion_that_runs_again_says_how_many_models() {
    let Some(world) = World::new("replan-confirm") else {
        return;
    };
    world.ran(7, &["run", "--json"]);
    world.changed("staging", 3, 8);
    world.changed("prod", 2, 9);
    // The results of `intermediate` are in the store: the two gold tables changed again run.
    change_big_orders(&world.files, 4);
    let revenue = "SELECT count(*) + 1 AS n FROM stg_orders";
    write(
        &world.files,
        "code/models/gold/finance/revenue.sql",
        revenue,
    );
    let prod = world.manifest("prod");
    let args = &PROMOTE[..4];
    let stopped = world.typed(10, args, Some("staging\n"), CancelToken::new());
    refused(&world, &stopped, "MG-1318", &prod);
    let shown = "Re-plan: 2 models run before publication\n";
    assert!(stopped.stderr.contains(shown), "{stopped:?}");
}
