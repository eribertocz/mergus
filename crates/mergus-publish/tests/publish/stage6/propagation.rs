//! MG-REQ-0819: the manifest carries each table's passed tests and active warnings; a warning
//! propagates through lineage, of any layer, to downstream gold tables, and clears once the
//! table and every upstream gold table pass. A table a run does not recompute keeps its own
//! counts from the previous manifest.

use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, QualityStatus};
use mergus_quality::{Action, Examples, Gate, TestResult};

use super::World;
use super::fixture::{kept, written};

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

/// The status and the `passed`, `warned` and `failed` counts of `name` in `manifest`.
fn quality(manifest: &MergusManifest, name: &str) -> (QualityStatus, i64, i64, i64) {
    let table = manifest.tables.iter().find(|t| t.name == name).unwrap();
    let q = &table.quality;
    (q.status, q.passed, q.warned, q.failed)
}

fn run(world: &mut World, tables: Vec<mergus_publish::GoldTable>) -> MergusManifest {
    let published = world.publish(tables).unwrap();
    world.manifest(&published.manifest_id)
}

#[test]
fn mg_req_0819_warning_propagates_and_clears() {
    let mut world = World::new();
    // `b` reads the silver model `s`, which reads the gold table `a`.
    world.lineage = [
        ("b".to_owned(), vec!["s".to_owned()]),
        ("s".to_owned(), vec!["a".to_owned()]),
    ]
    .into();

    // `a` warns: `b`, whose own test passed, is warned with its own counts.
    world.checks.gate = Gate::new(vec![
        test("a", Action::Block, 0),
        test("a", Action::Warn, 2),
        test("b", Action::Block, 0),
    ]);
    let manifest = run(&mut world, vec![written("a"), written("b")]);
    assert_eq!(quality(&manifest, "a"), (QualityStatus::Warned, 1, 1, 0));
    assert_eq!(quality(&manifest, "b"), (QualityStatus::Warned, 1, 0, 0));

    // Only `b` is recomputed and passes: `a` keeps its counts, so `b` stays warned.
    world.checks.gate = Gate::new(vec![test("b", Action::Block, 0)]);
    let manifest = run(&mut world, vec![kept("a"), written("b")]);
    assert_eq!(quality(&manifest, "a"), (QualityStatus::Warned, 1, 1, 0));
    assert_eq!(quality(&manifest, "b"), (QualityStatus::Warned, 1, 0, 0));

    // `a` is recomputed and passes: both warnings clear, `b` keeps its own counts.
    world.checks.gate = Gate::new(vec![
        test("a", Action::Block, 0),
        test("a", Action::Warn, 0),
    ]);
    let manifest = run(&mut world, vec![written("a"), kept("b")]);
    assert_eq!(quality(&manifest, "a"), (QualityStatus::Passed, 2, 0, 0));
    assert_eq!(quality(&manifest, "b"), (QualityStatus::Passed, 1, 0, 0));

    // A warning does not propagate upstream.
    world.checks.gate = Gate::new(vec![test("b", Action::Warn, 1)]);
    let manifest = run(&mut world, vec![kept("a"), written("b")]);
    assert_eq!(quality(&manifest, "a"), (QualityStatus::Passed, 2, 0, 0));
    assert_eq!(quality(&manifest, "b"), (QualityStatus::Warned, 0, 1, 0));
}
