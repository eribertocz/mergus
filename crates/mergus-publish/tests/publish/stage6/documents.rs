//! MG-REQ-0210.1, .3: stage 6 writes no catalog document that does not match the vendored
//! JSON Schema of the pinned Menura release, and no state that breaks a CAT-8 rule.

use std::collections::BTreeMap;

use mergus_adapter::VersionRef;
use mergus_catalog::{DocumentId, DocumentKind};
use mergus_contracts::names::{MENURA_CATALOG_STATE, MENURA_CATALOG_STATE_VERSION};
use mergus_publish::{PublicationStep, PublishError};
use serde_json::{Value, json};

use super::World;
use super::fixture::{catalog, written};

/// A `catalog_state` of no relation with the contract `contract`.
pub fn state(contract: &str) -> Value {
    json!({
        "contract": contract,
        "contract_version": MENURA_CATALOG_STATE_VERSION,
        "document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "relations": [],
    })
}

#[test]
fn mg_req_0210_invalid_document_is_not_published() {
    // The former contract name without its namespace is not a contract of the pinned release.
    let mut world = World::new();
    world.checks.state = Some(state("catalog_state"));
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert!(matches!(error, PublishError::InvalidDocument { .. }));
    assert_eq!(error.step(), Some(PublicationStep::Documents));
    assert_eq!(error.code(), "MG-1304");
    assert_eq!(
        world.entries().last().map(String::as_str),
        Some("documents")
    );
    assert_eq!(world.latest(), None);

    // A relation without `row_count_estimate` breaks the schema itself.
    let mut world = World::new();
    let mut broken = state(MENURA_CATALOG_STATE);
    broken["relations"] = json!([{"source": "a", "version": {"origin": "o", "snapshot": "1"}}]);
    world.checks.state = Some(broken);
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert!(error.to_string().contains("/relations/0"), "{error}");
    assert_eq!(world.latest(), None);

    // The same state, valid, is published.
    let mut world = World::new();
    world.checks.state = Some(state(MENURA_CATALOG_STATE));
    world.publish(vec![written("a"), written("b")]).unwrap();
    assert!(world.latest().is_some());
}

/// MG-REQ-0210.3: a state that matches the schema but names a relation its `catalog_schema`
/// lacks (CAT-8.4) stops the publication with `MG-0211`.
#[test]
fn mg_req_0210_state_breaking_cat8_is_not_published() {
    let mut world = World::new();
    let mut unknown = state(MENURA_CATALOG_STATE);
    unknown["relations"] = json!([{
        "source": "refunds",
        "row_count_estimate": 1,
        "version": {"origin": "ducklake:prod", "snapshot": "1"},
    }]);
    world.checks.state = Some(unknown);
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert!(matches!(error, PublishError::StateRule(_)), "{error}");
    assert_eq!(error.step(), Some(PublicationStep::Documents));
    assert_eq!(error.code(), "MG-0211");
    assert!(error.to_string().contains("CAT-8.4"), "{error}");
    assert_eq!(
        world.entries().last().map(String::as_str),
        Some("documents")
    );
    assert_eq!(world.latest(), None);
}

/// MG-REQ-0211: a publication whose version already has other documents, of either kind, leaves
/// them as they are and publishes nothing, and the next one has a version of its own.
#[test]
fn mg_req_0211_documents_never_replace_others_of_their_version() {
    let (id, schema, state) = documents(&VersionRef::new("1"), None);
    for kind in [DocumentKind::Schema, DocumentKind::State] {
        let mut world = World::new();
        let other = catalog(&world.files).write_document(kind, &id, b"{}");
        other.unwrap();
        let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
        assert_eq!(error.step(), Some(PublicationStep::Documents), "{error}");
        assert_eq!(world.latest(), None);
        let left = catalog(&world.files).read_document(kind, &id).unwrap();
        assert_eq!(left, b"{}", "{kind:?}");
        world.publish(vec![written("a"), written("b")]).unwrap();
        let manifest = world.manifest(&world.latest().unwrap());
        assert_eq!(manifest.state_document_id.snapshot.as_str(), "2");
    }
    // Its own, which it wrote before it stopped, are kept.
    let mut world = World::new();
    for (kind, bytes) in [(DocumentKind::Schema, schema), (DocumentKind::State, state)] {
        let own = catalog(&world.files).write_document(kind, &id, &bytes);
        own.unwrap();
    }
    world.publish(vec![written("a"), written("b")]).unwrap();
    let manifest = world.manifest(&world.latest().unwrap());
    assert_eq!(manifest.state_document_id.snapshot.as_str(), "1");
}

/// The identifier of the documents of `version`, a `catalog_schema` of no relation, valid
/// against Menura's schema (MG-REQ-0210.1), and `state`, or else a valid `catalog_state` of no
/// relation.
pub fn documents(version: &VersionRef, state: Option<&Value>) -> (DocumentId, Vec<u8>, Vec<u8>) {
    let id = DocumentId {
        origin: "ducklake:prod".to_owned(),
        snapshot: version.as_str().to_owned(),
    };
    let id = &id;
    let engine = mergus_catalog::EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let schema = mergus_catalog::catalog_schema(id, &engine, &[]).document;
    let state = match state {
        Some(state) => state.clone(),
        None => mergus_catalog::catalog_state(id, id, &[], &BTreeMap::new()).unwrap(),
    };
    let (schema, state) = (schema.to_string(), state.to_string());
    (id.clone(), schema.into_bytes(), state.into_bytes())
}
