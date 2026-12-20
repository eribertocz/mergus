//! MG-REQ-0805: with `strict_integrity = true`, an integrity check that returned rows also
//! blocks the publication after step 3, with `MG-0805`; an omitted check never blocks, and
//! by default a failed check does not block.

use mergus_menura::CheckKind;
use mergus_runtime::{
    CheckResult, CheckStatus, Integrity, OmitCause, OmittedCheck, PublicationStep,
};

use super::World;
use super::fixture::written;

fn result(check_id: &str, target: &str, failing_rows: i64) -> CheckResult {
    CheckResult {
        check_id: check_id.to_owned(),
        target: target.to_owned(),
        kind: CheckKind::OrphanKeys,
        definition_hash: "1".repeat(64),
        sources: vec![target.to_owned()],
        status: if failing_rows == 0 {
            CheckStatus::Passed
        } else {
            CheckStatus::Failed
        },
        failing_rows,
    }
}

fn omitted() -> OmittedCheck {
    OmittedCheck {
        check_id: "orders.late".to_owned(),
        target: "orders".to_owned(),
        cause: OmitCause::Timeout,
        build: false,
    }
}

fn failed() -> Integrity {
    Integrity {
        results: vec![
            result("orders.key", "orders", 0),
            result("orders.customer", "orders", 4),
            result("lines.order", "lines", 2),
        ],
        omitted: vec![omitted()],
    }
}

#[test]
fn mg_req_0805_strict_integrity_blocks() {
    // By default a failed check does not block.
    let mut world = World::new();
    world.checks.integrity = failed();
    assert!(world.publish(vec![written("a"), written("b")]).is_ok());

    // With `strict_integrity`, it blocks after step 3 and the pointer stays.
    let mut world = World::new();
    let first = world.publish(vec![written("a"), written("b")]).unwrap();
    world.strict = true;
    world.checks.integrity = failed();
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert_eq!(error.code(), "MG-0805");
    assert_eq!(error.step(), Some(PublicationStep::Integrity));
    let text = error.to_string();
    for part in [
        "`orders.customer` of `orders` returned 4 rows",
        "`lines.order` of `lines` returned 2 rows",
    ] {
        assert!(text.contains(part), "{text}");
    }
    assert!(!text.contains("orders.key"), "{text}");
    assert!(!text.contains("orders.late"), "{text}");
    let entries = world.log.entries();
    assert_eq!(entries.last().map(String::as_str), Some("integrity"));
    assert_eq!(world.latest().as_ref(), Some(&first.manifest_id));

    // An omitted check, or checks that all passed, never block.
    let mut world = World::new();
    world.strict = true;
    world.checks.integrity = Integrity {
        results: vec![result("orders.key", "orders", 0)],
        omitted: vec![omitted()],
    };
    assert!(world.publish(vec![written("a"), written("b")]).is_ok());
}
