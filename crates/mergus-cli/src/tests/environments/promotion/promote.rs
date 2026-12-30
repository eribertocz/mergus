//! MG-REQ-1222 and MG-REQ-1223: `mergus promote <env> --to prod` moves the `prod` pointer by
//! compare-and-swap to a manifest that copies the source's, or runs the source again first
//! when `prod` moved.

use std::path::Path;

use mergus_adapter_ducklake::store_catalog;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{PromotePorts, PromoteProject, Promotion, promote, read_source};
use mergus_ports::Timestamp;
use mergus_project::read_configuration;
use mergus_sim::{ClockFaults, SimClock, SimRandom};

use super::super::super::ROOT;
use super::super::{entry, only_diagnostic, step_of};
use super::{PROMOTE, World};

#[test]
fn mg_req_1222_promote_compare_and_swap() {
    let Some(world) = World::new("promote") else {
        return;
    };
    world.ran(7, &["run", "--json"]);
    let prod = world.manifest("prod");
    world.changed("staging", 2, 8);
    let staging = world.manifest("staging");
    refusals(&world);

    // `--dry-run` changes nothing.
    let dry = world.ran(24, &["promote", "staging", "--to", "prod", "--dry-run"]);
    assert!(dry.stdout.contains(&staging.manifest_id), "{dry:?}");
    assert_eq!(world.manifest("prod"), prod);

    // MG-REQ-1222.2: `prod` still names the base of `staging`: the pointer moves.
    let promoted = world.ran(25, &PROMOTE);
    let started = &promoted.of("run_started")[0];
    assert_eq!(started["command"], "promote");
    let new = world.manifest("prod");
    let previous = new.previous_manifest_id.as_deref();
    assert_eq!(previous, Some(prod.manifest_id.as_str()));
    assert_eq!(promoted.of("published")[0]["manifest_id"], new.manifest_id);
    assert_eq!(promoted.of("published")[0]["environment"], "prod");
    // MG-REQ-1222.4: its `run_id` is the new manifest's.
    assert_eq!(started["run_id"], new.run_id);
    assert_eq!(promoted.of("run_finished")[0]["exit_code"], 0);
    human(&world);
    lost_swap(&world);
}

/// MG-REQ-1222.1: only an environment of the `prod` store, only to `prod`; and a declared one.
fn refusals(world: &World) {
    for (seed, args) in [
        (20, ["promote", "prod", "--to", "prod", "--json"]),
        (21, ["promote", "dev", "--to", "prod", "--json"]),
        (22, ["promote", "staging", "--to", "staging", "--json"]),
    ] {
        let refused = world.run(seed, &args);
        let message = only_diagnostic(&refused, "MG-1208");
        assert!(message.contains("such as `staging`"), "{message}");
        assert_eq!(refused.exit, 1, "{refused:?}");
    }
    let unknown = world.run(23, &["promote", "stagin", "--to", "prod", "--json"]);
    only_diagnostic(&unknown, "MG-1201");
}

/// MG-REQ-1222.4: the human output names both manifests and the count of tables.
fn human(world: &World) {
    world.changed("staging", 0, 26);
    let next = world.manifest("staging");
    let human = world.ran(27, &["promote", "staging", "--to", "prod", "--yes"]);
    let current = world.manifest("prod");
    for text in [
        &next.manifest_id,
        &current.manifest_id,
        &format!("{} tables", next.tables.len()),
    ] {
        assert!(human.stdout.contains(text.as_str()), "{text}: {human:?}");
    }
}

/// MG-REQ-1222.3: `prod` moves while the promotion holds its source: the swap fails with
/// `MG-1210`, retryable, and nothing moves.
fn lost_swap(world: &World) {
    world.changed("staging", 1, 28);
    let root = Path::new(ROOT);
    let configuration = read_configuration(&world.files, root).unwrap();
    let project = PromoteProject {
        root,
        configuration: &configuration,
    };
    let source = read_source(&world.files, project, "staging").unwrap();
    assert!(source.instant());
    world.ran(29, &["run", "--json"]);
    let moved = world.manifest("prod");
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let store = store_catalog(&configuration.warehouse(root), None).unwrap();
    let ports = PromotePorts {
        files: &world.files,
        clock: &clock,
        random: &SimRandom::new(30),
        database: None,
        store: &store,
    };
    let promotion = Promotion {
        run_id: "0af7651916cd43dd8448eb211c80319c",
        mergus_version: "0.8.0",
    };
    let error = promote(ports, project, &source, promotion).unwrap_err();
    assert_eq!(error.code(), Some("MG-1210"));
    assert_eq!(world.manifest("prod"), moved);
}

#[test]
fn mg_req_1223_promotion_reuses_verified_tables() {
    let Some(world) = World::new("instant") else {
        return;
    };
    world.ran(7, &["run", "--json"]);
    let prod = world.manifest("prod");
    world.changed("staging", 2, 8);
    let staging = world.manifest("staging");
    let executed = world.git.menura_runs();
    let promoted = world.ran(9, &PROMOTE);

    // MG-REQ-1223.1: nothing computed or checked again; the tables and documents copied.
    assert!(promoted.of("step_started").is_empty(), "{promoted:?}");
    assert_eq!(world.git.menura_runs(), executed);
    copied(&world.manifest("prod"), &staging, &prod);
    replanned(&world);
    dry_replan(&world);
}

/// MG-REQ-1223.1: `new` copies `staging` and chains to `prod`.
fn copied(new: &MergusManifest, staging: &MergusManifest, prod: &MergusManifest) {
    assert_eq!(new.environment, "prod");
    assert_eq!(new.catalogs, staging.catalogs);
    assert_eq!(new.tables, staging.tables);
    assert_eq!(new.schema_document_id, staging.schema_document_id);
    assert_eq!(new.state_document_id, staging.state_document_id);
    assert_eq!(new.model_hash, staging.model_hash);
    assert_eq!(new.source_commit, staging.source_commit);
    let previous = new.previous_manifest_id.as_deref();
    assert_eq!(previous, Some(prod.manifest_id.as_str()));
    assert_eq!(new.previous_hash.as_deref(), Some(prod.hash.as_str()));
    assert_eq!(new.base_manifest_id, None);
    assert_ne!(new.manifest_id, staging.manifest_id);
    assert_ne!(new.hash, staging.hash);
}

/// MG-REQ-1223.2: `prod` advanced since `staging` planned: the promotion says so, runs
/// `staging` again, which recomputes only what changed against the new `prod` manifest,
/// then promotes the manifest that run published.
fn replanned(world: &World) {
    world.changed("prod", 0, 10);
    let advanced = world.manifest("prod");
    super::super::forget_candidates(&world.files);
    super::change_big_orders(&world.files, 1);
    let replanned = world.ran(11, &PROMOTE);
    let skipped = ("skip".to_owned(), "result_available".to_owned());
    assert_eq!(step_of(&replanned, "gold.sales.orders"), skipped);
    assert_eq!(step_of(&replanned, "gold.sales.big_orders").0, "compute");
    let rerun = world.manifest("staging");
    let base = rerun.base_manifest_id.as_deref();
    assert_eq!(base, Some(advanced.manifest_id.as_str()));
    let last = world.manifest("prod");
    let previous = last.previous_manifest_id.as_deref();
    assert_eq!(previous, Some(advanced.manifest_id.as_str()));
    assert_eq!(last.tables, rerun.tables);
    let published = replanned.of("published");
    assert_eq!(published.len(), 2, "{replanned:?}");
    assert_eq!(published[0]["environment"], "staging");
    assert_eq!(published[1]["manifest_id"], last.manifest_id);
    let orders = |manifest| &entry(manifest, "gold.sales.orders").physical;
    assert_eq!(orders(&last), orders(&advanced));
}

/// With `--dry-run`, a promotion that must run again prints the plan and moves nothing.
fn dry_replan(world: &World) {
    world.changed("prod", 2, 12);
    let before = world.manifest("prod");
    let dry = world.ran(
        13,
        &["promote", "staging", "--to", "prod", "--dry-run", "--json"],
    );
    assert_eq!(dry.of("plan_ready").len(), 1, "{dry:?}");
    assert!(dry.of("step_started").is_empty(), "{dry:?}");
    assert_eq!(world.manifest("prod"), before);
}
