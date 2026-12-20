//! MG-REQ-0145, INV-06 asserted at runtime: stage 6 writes no catalog document and no
//! manifest that holds a secret value the process read. The publication stops with an
//! internal error, `MG-1304`, and the pointer does not move.

use mergus_ports::Environment;
use mergus_runtime::PublishError;
use mergus_security::{SecretRef, Witness};
use mergus_sim::SimEnvironment;

use super::World;
use super::fixture::written;

/// A witness that read `value` as the secret `token`.
fn witness(value: &str) -> Witness {
    let witness = Witness::new();
    let variable = SecretRef::from_name("token").unwrap().variable();
    let environment = SimEnvironment::new([(variable.as_str(), value)], None);
    assert_eq!(
        witness.environment(&environment).var(&variable).as_deref(),
        Some(value)
    );
    witness
}

/// Publishes with a witness that read `value`, and returns the error, checked to be the
/// internal error of INV-06 with nothing published.
fn refused(value: &str) -> String {
    let mut world = World::new();
    world.witness = Some(witness(value));
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert!(matches!(error, PublishError::Invariant { .. }), "{error}");
    assert_eq!(error.code(), "MG-1304");
    assert_eq!(world.latest(), None);
    let message = error.to_string();
    assert!(message.contains("INV-06 does not hold"), "{message}");
    assert!(!message.contains(value), "{message}");
    message
}

#[test]
fn mg_req_0145_no_secret_in_manifest_or_catalog() {
    // The run id is in the manifest only.
    let message = refused("0af7651916cd43dd8448eb211c80319c");
    assert!(
        message.contains("the manifest holds a secret value"),
        "{message}"
    );
    // The origin of the gold is in the catalog documents, written first.
    let message = refused("ducklake:prod");
    assert!(message.contains("the catalog document"), "{message}");
    // A witness that read nothing found lets the publication through.
    let mut world = World::new();
    world.witness = Some(witness("a value written nowhere"));
    world.publish(vec![written("a"), written("b")]).unwrap();
    assert!(world.latest().is_some());
}
