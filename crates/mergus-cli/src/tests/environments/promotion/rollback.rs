//! MG-REQ-1226: `mergus rollback <env>` withdraws the current manifest and moves the pointer
//! back to the first earlier manifest never withdrawn, by compare-and-swap.

use std::path::Path;

use mergus_catalog::{CatalogStore, ManifestId, Rollback, parse_rfc3339};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::{Clock, Timestamp};
use mergus_project::read_configuration;
use mergus_runtime::{find_rollback, roll_back};
use mergus_sim::{ClockFaults, SimClock};
use serde_json::Value;

use super::super::super::{Outcome, ROOT};
use super::super::only_diagnostic;
use super::World;

/// The id of `manifest`, parsed.
fn id(manifest: &MergusManifest) -> ManifestId {
    ManifestId::parse(&manifest.manifest_id).unwrap()
}

/// The one document `outcome` printed alone, checked against `mergus_rollback`.
fn document(outcome: &Outcome) -> Value {
    assert_eq!(outcome.stdout.lines().count(), 1, "{outcome:?}");
    let document: Value = serde_json::from_str(&outcome.stdout).unwrap();
    assert_eq!(document["contract"], "mergus_rollback");
    assert_eq!(document["contract_version"], 1);
    document
}

#[test]
fn mg_req_1226_rollback_previous_manifest() {
    let Some(world) = World::new("rollback") else {
        return;
    };
    world.ran(7, &["run", "--json"]);
    let first = world.manifest("prod");
    // MG-REQ-1226.1: the first manifest has no previous one.
    let none = world.run(8, &["rollback", "prod", "--json"]);
    only_diagnostic(&none, "MG-1211");
    assert_eq!(none.exit, 1, "{none:?}");
    assert_eq!(none.of("run_started")[0]["command"], "rollback");
    refusals(&world);

    world.changed("prod", 2, 9);
    let second = world.manifest("prod");
    world.changed("prod", 1, 10);
    let third = world.manifest("prod");
    // `second` is withdrawn already: the rollback skips it.
    let gold = CatalogStore::local(&world.files, &world.gold);
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let rollback = Rollback {
        environment: "prod",
        current: &id(&third),
        target: &id(&third),
        withdrawn: &[id(&second)],
        reason: "rollback",
        at: clock.now(),
        clock: &clock,
    };
    gold.roll_back(&rollback).unwrap();
    rolled_back(&world, &gold, &first, &third);
    // Every earlier manifest is withdrawn now.
    only_diagnostic(&world.run(13, &["rollback", "prod", "--json"]), "MG-1211");
    human(&world, &first);
    window_and_swap(&world);
}

/// MG-REQ-1226.3 to .5: `third` rolls back to `first`, skipping `second`, once with
/// `--dry-run`, which changes nothing.
fn rolled_back(
    world: &World,
    gold: &CatalogStore<'_>,
    first: &MergusManifest,
    third: &MergusManifest,
) {
    // MG-REQ-1226.5: `--dry-run` finds the manifests and changes nothing.
    let dry = world.ran(11, &["rollback", "prod", "--dry-run", "--json"]);
    let planned = document(&dry);
    assert_eq!(planned["dry_run"], true);
    assert_eq!(planned["manifest_id"], first.manifest_id);
    assert_eq!(world.manifest("prod"), *third);
    assert_eq!(gold.withdrawal("prod", &id(third)).unwrap(), None);

    // MG-REQ-1226.3 and .4: the marker of `third`, then the pointer to `first`.
    let rolled = world.ran(12, &["rollback", "prod", "--json", "--yes"]);
    let done = document(&rolled);
    assert_eq!(done["environment"], "prod");
    assert_eq!(done["withdrawn_manifest_id"], third.manifest_id);
    assert_eq!(done["manifest_id"], first.manifest_id);
    assert_eq!(done["published_at"], first.published_at);
    assert_eq!(done["dry_run"], false);
    assert_eq!(world.manifest("prod"), *first);
    let marker = gold.withdrawal("prod", &id(third)).unwrap().unwrap();
    assert_eq!(marker.replaced_by, id(first));
    assert_eq!(marker.reason, "rollback");
}

/// An undeclared environment stops with `MG-1201`; one that never published with `MG-1206`.
fn refusals(world: &World) {
    only_diagnostic(&world.run(30, &["rollback", "stagin", "--json"]), "MG-1201");
    only_diagnostic(&world.run(31, &["rollback", "dev", "--json"]), "MG-1206");
}

/// MG-REQ-1226.4: the human output names both manifests and when the current one was
/// published.
fn human(world: &World, first: &MergusManifest) {
    world.changed("prod", 0, 14);
    let fourth = world.manifest("prod");
    let human = world.ran(15, &["rollback", "prod", "--yes"]);
    for text in [&fourth.manifest_id, &first.manifest_id, &first.published_at] {
        assert!(human.stdout.contains(text.as_str()), "{text}: {human:?}");
    }
    assert_eq!(world.manifest("prod"), *first);
}

/// MG-REQ-1226.2: a previous manifest past its `readable_until` stops with `MG-1212`;
/// MG-REQ-1226.3: a pointer moved meanwhile stops with `MG-1213`; neither moves the pointer.
fn window_and_swap(world: &World) {
    world.changed("prod", 3, 16);
    let current = world.manifest("prod");
    let root = Path::new(ROOT);
    let configuration = read_configuration(&world.files, root).unwrap();
    let prod = configuration.for_environment("prod").unwrap();
    let previous = world.previous(&current);
    let late = parse_rfc3339(&previous.readable_until).unwrap();
    let expired = find_rollback(&world.files, root, &prod, "prod", late).unwrap_err();
    assert_eq!(expired.code(), Some("MG-1212"));
    assert!(expired.to_string().contains(&previous.readable_until));

    let now = parse_rfc3339(&current.published_at).unwrap();
    let plan = find_rollback(&world.files, root, &prod, "prod", now).unwrap();
    world.changed("prod", 2, 17);
    let moved = world.manifest("prod");
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let lost = roll_back(&world.files, &clock, (root, &prod), &plan).unwrap_err();
    assert_eq!(lost.code(), Some("MG-1213"));
    assert!(lost.to_string().contains(&current.manifest_id));
    assert_eq!(world.manifest("prod"), moved);
}

impl World {
    /// The manifest `manifest` names as its predecessor.
    fn previous(&self, manifest: &MergusManifest) -> MergusManifest {
        let gold = CatalogStore::local(&self.files, &self.gold);
        let previous = manifest.previous_manifest_id.as_deref().unwrap();
        let bytes = gold
            .read_manifest(&ManifestId::parse(previous).unwrap())
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
}
