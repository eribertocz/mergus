//! MG-REQ-1121.3: at publication, each table is `stale` when older than its freshness target,
//! else `degraded` when its quality warned, else `healthy`, with the reason of MG-REQ-1121.2.

use mergus_contracts::generated::mergus_manifest_v1::{Health, HealthStatus, MergusManifest};
use mergus_quality::{Action, Examples, Gate, TestResult};

use super::World;
use super::fixture::written;

/// The result of one test of `model`.
fn test(model: &str, action: Action, failing_rows: i64) -> TestResult {
    TestResult {
        model: model.to_owned(),
        test: "not_null(id)".to_owned(),
        action,
        failing_rows,
        total_rows: 3,
        examples: Examples::Keys(Vec::new()),
    }
}

/// The health of `name` in `manifest`.
fn health(manifest: &MergusManifest, name: &str) -> Health {
    let table = manifest.tables.iter().find(|t| t.name == name).unwrap();
    table.health.clone()
}

#[test]
fn mg_req_1121_manifest_carries_health_at_publication() {
    let mut world = World::new();
    world.checks.gate = Gate::new(vec![test("a", Action::Warn, 1), test("b", Action::Warn, 2)]);
    // The clock is at 2026-11-29T12:00:00Z: `a` is three hours old for a target of one hour.
    let mut a = written("a");
    a.entry.freshness.data_as_of = Some("2026-11-29T09:00:00.000Z".to_owned());
    a.entry.freshness.fresh = Some("1h".to_owned());
    let published = world.publish(vec![a, written("b")]).unwrap();
    let manifest = world.manifest(&published.manifest_id);
    let stale = health(&manifest, "a");
    assert_eq!(stale.status, HealthStatus::Stale);
    assert_eq!(
        stale.reason.as_deref(),
        Some("data as of 2026-11-29T09:00:00.000Z, older than 1h; 1 tests warned")
    );
    let degraded = health(&manifest, "b");
    assert_eq!(degraded.status, HealthStatus::Degraded);
    assert_eq!(degraded.reason.as_deref(), Some("1 tests warned"));

    // Once `a` passes and is fresh, both are healthy, with no reason.
    world.checks.gate = Gate::new(vec![test("a", Action::Warn, 0)]);
    let mut a = written("a");
    a.entry.freshness.data_as_of = Some("2026-11-29T11:30:00.000Z".to_owned());
    a.entry.freshness.fresh = Some("1h".to_owned());
    let published = world.publish(vec![a, written("b")]).unwrap();
    let manifest = world.manifest(&published.manifest_id);
    for name in ["a", "b"] {
        let healthy = Health {
            status: HealthStatus::Healthy,
            reason: None,
        };
        assert_eq!(health(&manifest, name), healthy, "{name}");
    }
}
