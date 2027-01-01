//! MG-REQ-1121.3 and MG-REQ-0259.3: at publication, each table is `stale` when it is in breach
//! of its freshness target (MG-REQ-0732.1), else `degraded` when its quality warned, else
//! `healthy`, with the reason of MG-REQ-1121.2.

use mergus_contracts::generated::mergus_manifest_v1::{Health, HealthStatus, MergusManifest};
use mergus_quality::{Action, Examples, Gate, TestResult};

use super::World;
use super::fixture::written;

/// The result of one test of `model`.
fn test(model: &str, action: Action, failing_rows: i64) -> TestResult {
    TestResult {
        model: model.to_owned(),
        test: "id: {required: true}".to_owned(),
        action,
        rule: None,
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
    // `a` is in breach: its inputs were last checked three hours ago, for a target of one
    // hour. No manifest is written to mark it; the publication carries `stale`.
    let mut a = written("a");
    a.entry.freshness.fresh = Some("1h".to_owned());
    world.breaches.insert(
        "a".to_owned(),
        mergus_ops::breach_reason("2026-11-29T09:00:00.000Z", "1h"),
    );
    let published = world.publish(vec![a, written("b")]).unwrap();
    let manifest = world.manifest(&published.manifest_id);
    let stale = health(&manifest, "a");
    assert_eq!(stale.status, HealthStatus::Stale);
    assert_eq!(
        stale.reason.as_deref(),
        Some("inputs last checked 2026-11-29T09:00:00.000Z, older than 1h; 1 tests warned")
    );
    let degraded = health(&manifest, "b");
    assert_eq!(degraded.status, HealthStatus::Degraded);
    assert_eq!(degraded.reason.as_deref(), Some("1 tests warned"));

    // Once `a` passes and is fresh, both are healthy, with no reason.
    world.checks.gate = Gate::new(vec![test("a", Action::Warn, 0)]);
    world.breaches.clear();
    let mut a = written("a");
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
