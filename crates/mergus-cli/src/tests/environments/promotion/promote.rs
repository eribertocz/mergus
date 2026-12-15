//! MG-REQ-1222 and MG-REQ-1223: `mergus promote <env> --to prod` moves the `prod` pointer by
//! compare-and-swap to a manifest that copies the source's, or runs the source again first
//! when `prod` moved.

use mergus_project::read_configuration;
use mergus_runtime::{PromotePorts, PromoteProject, Promotion, promote, read_source};
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use std::path::Path;

use super::super::super::ROOT;
use super::super::super::publish::lake;
use super::super::{entry, forget_candidates, manifest_of, only_diagnostic, step_of};
use super::{Git, change_big_orders, ran_git, run_git, shared};

#[test]
fn mg_req_1222_promote_compare_and_swap() {
    let Some((gold, database)) = lake("promote") else {
        return;
    };
    let files = shared(&gold);
    let git = Git::on_main();
    ran_git(&files, &database, &git, 7, &["run", "--json"]);
    let prod = manifest_of(&files, &gold, "prod").unwrap();
    forget_candidates(&files);
    change_big_orders(&files, 2);
    ran_git(
        &files,
        &database,
        &git,
        8,
        &["run", "--env", "staging", "--json"],
    );
    let staging = manifest_of(&files, &gold, "staging").unwrap();

    // MG-REQ-1222.1: only an environment of the `prod` store, only to `prod`.
    for (seed, args) in [
        (20, ["promote", "prod", "--to", "prod", "--json"]),
        (21, ["promote", "dev", "--to", "prod", "--json"]),
        (22, ["promote", "staging", "--to", "staging", "--json"]),
    ] {
        let refused = run_git(&files, &database, &git, seed, &args);
        let message = only_diagnostic(&refused, "MG-1208");
        assert!(message.contains("such as `staging`"), "{message}");
        assert_eq!(refused.exit, 1, "{refused:?}");
    }
    let unknown = run_git(
        &files,
        &database,
        &git,
        23,
        &["promote", "stagin", "--to", "prod", "--json"],
    );
    only_diagnostic(&unknown, "MG-1201");

    // `--dry-run` changes nothing.
    let dry = ran_git(
        &files,
        &database,
        &git,
        24,
        &["promote", "staging", "--to", "prod", "--dry-run"],
    );
    assert!(dry.stdout.contains(&staging.manifest_id), "{dry:?}");
    assert_eq!(manifest_of(&files, &gold, "prod").unwrap(), prod);

    // MG-REQ-1222.2: `prod` still names the base of `staging`: the pointer moves.
    let promoted = ran_git(
        &files,
        &database,
        &git,
        25,
        &["promote", "staging", "--to", "prod", "--json"],
    );
    let started = &promoted.of("run_started")[0];
    assert_eq!(started["command"], "promote");
    let new = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(
        new.previous_manifest_id.as_deref(),
        Some(prod.manifest_id.as_str())
    );
    assert_eq!(promoted.of("published")[0]["manifest_id"], new.manifest_id);
    assert_eq!(promoted.of("published")[0]["environment"], "prod");
    // MG-REQ-1222.4: its `run_id` is the new manifest's.
    assert_eq!(started["run_id"], new.run_id);
    assert_eq!(promoted.of("run_finished")[0]["exit_code"], 0);

    // The human output names both manifests and the count of tables.
    forget_candidates(&files);
    change_big_orders(&files, 0);
    ran_git(
        &files,
        &database,
        &git,
        26,
        &["run", "--env", "staging", "--json"],
    );
    let next = manifest_of(&files, &gold, "staging").unwrap();
    let human = ran_git(
        &files,
        &database,
        &git,
        27,
        &["promote", "staging", "--to", "prod"],
    );
    let current = manifest_of(&files, &gold, "prod").unwrap();
    for text in [
        &next.manifest_id,
        &current.manifest_id,
        &format!("{} tables", next.tables.len()),
    ] {
        assert!(human.stdout.contains(text.as_str()), "{text}: {human:?}");
    }

    // MG-REQ-1222.3: `prod` moves while the promotion holds its source: the swap fails with
    // `MG-1210`, retryable, and nothing moves.
    forget_candidates(&files);
    change_big_orders(&files, 1);
    ran_git(
        &files,
        &database,
        &git,
        28,
        &["run", "--env", "staging", "--json"],
    );
    let root = Path::new(ROOT);
    let configuration = read_configuration(&files, root).unwrap();
    let project = PromoteProject {
        root,
        configuration: &configuration,
    };
    let source = read_source(&files, project, "staging").unwrap();
    assert!(source.instant());
    ran_git(&files, &database, &git, 29, &["run", "--json"]);
    let moved = manifest_of(&files, &gold, "prod").unwrap();
    let clock = SimClock::new(
        1,
        mergus_ports::Timestamp::from_unix_nanos(0),
        ClockFaults::default(),
    );
    let ports = PromotePorts {
        files: &files,
        clock: &clock,
        random: &SimRandom::new(30),
    };
    let promotion = Promotion {
        run_id: "0af7651916cd43dd8448eb211c80319c",
        mergus_version: "0.8.0",
    };
    let error = promote(ports, project, &source, promotion).unwrap_err();
    assert_eq!(error.code(), Some("MG-1210"));
    assert_eq!(manifest_of(&files, &gold, "prod").unwrap(), moved);
}

#[test]
fn mg_req_1223_promotion_reuses_verified_tables() {
    let Some((gold, database)) = lake("instant") else {
        return;
    };
    let files = shared(&gold);
    let git = Git::on_main();
    ran_git(&files, &database, &git, 7, &["run", "--json"]);
    let prod = manifest_of(&files, &gold, "prod").unwrap();
    forget_candidates(&files);
    change_big_orders(&files, 2);
    ran_git(
        &files,
        &database,
        &git,
        8,
        &["run", "--env", "staging", "--json"],
    );
    let staging = manifest_of(&files, &gold, "staging").unwrap();
    let executed = git.menura_runs();
    let promoted = ran_git(
        &files,
        &database,
        &git,
        9,
        &["promote", "staging", "--to", "prod", "--json"],
    );

    // MG-REQ-1223.1: nothing computed or checked again; the tables and documents copied.
    assert!(promoted.of("step_started").is_empty(), "{promoted:?}");
    assert_eq!(git.menura_runs(), executed);
    let new = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(new.environment, "prod");
    assert_eq!(new.catalogs, staging.catalogs);
    assert_eq!(new.tables, staging.tables);
    assert_eq!(new.schema_document_id, staging.schema_document_id);
    assert_eq!(new.state_document_id, staging.state_document_id);
    assert_eq!(new.model_hash, staging.model_hash);
    assert_eq!(new.source_commit, staging.source_commit);
    assert_eq!(
        new.previous_manifest_id.as_deref(),
        Some(prod.manifest_id.as_str())
    );
    assert_eq!(new.previous_hash.as_deref(), Some(prod.hash.as_str()));
    assert_eq!(new.base_manifest_id, None);
    assert_ne!(new.manifest_id, staging.manifest_id);
    assert_ne!(new.hash, staging.hash);

    // MG-REQ-1223.2: `prod` advanced since `staging` planned: the promotion says so, runs
    // `staging` again, which recomputes only what changed against the new `prod` manifest,
    // then promotes the manifest that run published.
    forget_candidates(&files);
    change_big_orders(&files, 0);
    ran_git(&files, &database, &git, 10, &["run", "--json"]);
    let advanced = manifest_of(&files, &gold, "prod").unwrap();
    forget_candidates(&files);
    change_big_orders(&files, 1);
    let replanned = ran_git(
        &files,
        &database,
        &git,
        11,
        &["promote", "staging", "--to", "prod", "--json"],
    );
    assert_eq!(
        step_of(&replanned, "orders"),
        ("skip".to_owned(), "result_available".to_owned())
    );
    assert_eq!(step_of(&replanned, "big_orders").0, "compute");
    let rerun = manifest_of(&files, &gold, "staging").unwrap();
    assert_eq!(
        rerun.base_manifest_id.as_deref(),
        Some(advanced.manifest_id.as_str())
    );
    let last = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(
        last.previous_manifest_id.as_deref(),
        Some(advanced.manifest_id.as_str())
    );
    assert_eq!(last.tables, rerun.tables);
    let published = replanned.of("published");
    assert_eq!(published.len(), 2, "{replanned:?}");
    assert_eq!(published[0]["environment"], "staging");
    assert_eq!(published[1]["manifest_id"], last.manifest_id);
    assert_eq!(
        entry(&last, "gold.sales.orders").physical,
        entry(&advanced, "gold.sales.orders").physical
    );

    // With `--dry-run`, a promotion that must run again prints the plan and moves nothing.
    forget_candidates(&files);
    change_big_orders(&files, 2);
    ran_git(&files, &database, &git, 12, &["run", "--json"]);
    let before = manifest_of(&files, &gold, "prod").unwrap();
    let dry = ran_git(
        &files,
        &database,
        &git,
        13,
        &["promote", "staging", "--to", "prod", "--dry-run", "--json"],
    );
    assert_eq!(dry.of("plan_ready").len(), 1, "{dry:?}");
    assert!(dry.of("step_started").is_empty(), "{dry:?}");
    assert_eq!(manifest_of(&files, &gold, "prod").unwrap(), before);
}
