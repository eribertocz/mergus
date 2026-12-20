//! Every stored manifest of an environment, with its withdrawn marker (MG-REQ-1123.2,
//! MG-REQ-0256).

#[cfg(test)]
use crate::common;

use std::path::Path;
use std::sync::LazyLock;

use common::{manifest, manifest_id, objects};
use mergus_catalog::{
    CatalogStore, ManifestAt, ManifestId, Publication, Rollback, Sealed, parse_rfc3339, seal,
};
use mergus_ports::real::RealClock;
use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::SimFileSystem;

/// The clock that paces the tries of a busy pointer lock.
static CLOCK: LazyLock<RealClock> = LazyLock::new(RealClock::new);

#[cfg(test)]
/// Publishes `1 <- 2` in `prod` and `3` in `dev`, then rolls `prod` back to 1, withdrawing 2.
fn history(store: &CatalogStore<'_>) -> [Sealed; 2] {
    let mut body = manifest(&manifest_id('1'), None);
    body.published_at = "2026-11-18T10:00:00.000Z".to_owned();
    let first = seal(body, None).unwrap();
    let mut body = manifest(&manifest_id('2'), Some(first.manifest_id()));
    body.state_document_id.snapshot = "2".to_owned();
    body.published_at = "2026-11-18T11:00:00.000Z".to_owned();
    let second = seal(body, Some(first.hash())).unwrap();
    let mut other = manifest(&manifest_id('3'), None);
    other.environment = "dev".to_owned();
    other.state_document_id.snapshot = "3".to_owned();
    let other = seal(other, None).unwrap();
    for (index, sealed) in [&first, &second, &other].into_iter().enumerate() {
        let schema: &[u8] = b"schema";
        store
            .publish(&Publication {
                schema: (index != 1).then_some(schema),
                state: b"state",
                manifest: sealed,
                moved_at: Timestamp::from_unix_nanos(0),
                clock: &*CLOCK,
            })
            .unwrap();
    }
    let withdrawn = [second.manifest_id().clone()];
    store
        .roll_back(&Rollback {
            environment: "prod",
            current: second.manifest_id(),
            target: first.manifest_id(),
            withdrawn: &withdrawn,
            reason: "bad data",
            at: Timestamp::from_unix_nanos(1_795_000_000_123_000_000),
            clock: &*CLOCK,
        })
        .unwrap();
    [first, second]
}

#[cfg(test)]
/// Checks the listing of `prod` in `store` against `published`.
fn listed(store: &CatalogStore<'_>, published: &[Sealed; 2]) {
    let stored = store.manifests("prod").unwrap();
    let ids: Vec<&ManifestId> = stored.iter().map(|stored| &stored.id).collect();
    assert_eq!(
        ids,
        [published[0].manifest_id(), published[1].manifest_id()]
    );
    assert_eq!(stored[0].bytes, published[0].bytes());
    assert_eq!(stored[0].withdrawal, None);
    let marker = stored[1].withdrawal.as_ref().unwrap();
    assert_eq!(&marker.replaced_by, published[0].manifest_id());
    assert_eq!(marker.withdrawn_at, "2026-11-18T11:06:40.123Z");
    assert!(store.manifests("staging").unwrap().is_empty());
}

#[test]
fn mg_req_1123_catalog_lists_the_manifests_of_an_environment() {
    let files = SimFileSystem::new();
    let gold = Path::new("/gold");
    let local = CatalogStore::local(&files, gold);
    assert!(local.manifests("prod").unwrap().is_empty());
    let published = history(&local);
    listed(&local, &published);
    files
        .write(Path::new("/gold/catalog/manifests/notes.txt"), b"x")
        .unwrap();
    listed(&local, &published);

    let objects = objects();
    let remote = CatalogStore::object(&objects, "s3://bucket/gold");
    let published = history(&remote);
    listed(&remote, &published);
}

#[cfg(test)]
/// The manifest `prod` named at `at`, and whether it was withdrawn later.
fn named(store: &CatalogStore<'_>, at: &str) -> Option<(ManifestId, bool)> {
    let at = parse_rfc3339(at).unwrap();
    store.manifest_at("prod", at).unwrap().map(
        |ManifestAt {
             id,
             withdrawn_later,
             ..
         }| (id, withdrawn_later),
    )
}

#[test]
fn mg_req_1123_catalog_finds_the_manifest_the_pointer_named_at_a_time() {
    let files = SimFileSystem::new();
    let store = CatalogStore::local(&files, Path::new("/gold"));
    assert_eq!(named(&store, "2026-11-18T10:00:00Z"), None);
    let [first, second] = history(&store);
    let (first, second) = (first.manifest_id().clone(), second.manifest_id().clone());
    assert_eq!(named(&store, "2026-11-18T09:59:59.999Z"), None);
    assert_eq!(
        named(&store, "2026-11-18T10:00:00Z"),
        Some((first.clone(), false))
    );
    assert_eq!(
        named(&store, "2026-11-18T11:00:00Z"),
        Some((second.clone(), true))
    );
    assert_eq!(
        named(&store, "2026-11-18T11:06:40.122Z"),
        Some((second, true))
    );
    assert_eq!(
        named(&store, "2026-11-18T11:06:40.123Z"),
        Some((first.clone(), false))
    );
    assert_eq!(named(&store, "2027-01-01T00:00:00Z"), Some((first, false)));
}
