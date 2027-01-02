//! The rollback of an environment (MG-REQ-1224): which manifest it goes back to, and what
//! refuses it.

use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_ports::Timestamp;
use mergus_sim::SimFileSystem;
use mergus_upkeep::{RollbackError, RollbackPlan, find_rollback, roll_back};

use crate::support::{NOW, PROJECT, PUBLISHED, ROOT, clock, configuration, id, project, publish};

/// After [`NOW`].
const LATER: &str = "2026-12-01T00:00:00.000Z";

/// The rollback of `prod` found at `now`.
fn found(files: &SimFileSystem, now: Timestamp) -> Result<RollbackPlan, RollbackError> {
    find_rollback(files, Path::new(ROOT), &configuration(files), "prod", now)
}

/// Moves the pointer of `prod` as `plan` says.
fn rolled_back(files: &SimFileSystem, plan: &RollbackPlan) -> Result<(), RollbackError> {
    let project = (Path::new(ROOT), &configuration(files));
    roll_back(files, &clock(), project, plan)
}

/// The manifest `prod` names.
fn current(files: &SimFileSystem) -> String {
    let store = CatalogStore::local(files, Path::new(PUBLISHED));
    store.latest("prod").unwrap().unwrap().as_str().to_owned()
}

#[test]
fn mg_req_1224_each_rollback_goes_to_the_previous_manifest_not_withdrawn() {
    let files = project(&[("code/project.toml", PROJECT)]);
    publish(&files, "123", LATER);
    let plan = found(&files, NOW).unwrap();
    assert_eq!(plan.environment(), "prod");
    assert_eq!(plan.withdrawn_manifest_id(), id('3').as_str());
    assert_eq!(plan.withdrawn_published_at(), "2026-11-23T12:00:00.000Z");
    assert_eq!(plan.manifest_id(), id('2').as_str());
    assert_eq!(plan.published_at(), "2026-11-22T12:00:00.000Z");
    assert_eq!(
        current(&files),
        id('3').as_str(),
        "finding it moves nothing"
    );
    rolled_back(&files, &plan).unwrap();
    assert_eq!(current(&files), id('2').as_str());

    // The pointer moved: the same plan is refused.
    let moved = rolled_back(&files, &plan).unwrap_err();
    assert_eq!(moved.code(), Some("MG-1213"));
    let expected = RollbackError::Moved {
        environment: "prod".to_owned(),
        expected: id('3').as_str().to_owned(),
    };
    assert_eq!(moved, expected);

    let plan = found(&files, NOW).unwrap();
    assert_eq!(plan.manifest_id(), id('1').as_str());
    rolled_back(&files, &plan).unwrap();
    let none = found(&files, NOW).unwrap_err();
    assert_eq!(none.code(), Some("MG-1211"));
    let expected = RollbackError::NoPrevious {
        environment: "prod".to_owned(),
        current: id('1').as_str().to_owned(),
    };
    assert_eq!(none, expected);
}

#[test]
fn mg_req_1224_a_withdrawn_manifest_is_passed_over() {
    let files = project(&[("code/project.toml", PROJECT)]);
    publish(&files, "123", LATER);
    let plan = found(&files, NOW).unwrap();
    rolled_back(&files, &plan).unwrap();
    // The pointer comes back to `3`, and its predecessor `2` is withdrawn.
    let plan = found(&files, NOW).unwrap();
    rolled_back(&files, &plan).unwrap();
    crate::support::point(&files, &id('3'));
    let plan = found(&files, NOW).unwrap();
    assert_eq!(plan.withdrawn_manifest_id(), id('3').as_str());
    assert_eq!(plan.manifest_id(), id('1').as_str());
}

#[test]
fn mg_req_1224_an_environment_without_a_readable_manifest_is_refused() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let never = found(&files, NOW).unwrap_err();
    assert_eq!(never.code(), Some("MG-1206"));
    let expected = RollbackError::NeverPublished {
        environment: "prod".to_owned(),
    };
    assert_eq!(never, expected);

    // It is readable until an instant, which is out.
    publish(&files, "12", "2026-11-22T23:15:14.000Z");
    let expired = found(&files, NOW).unwrap_err();
    assert_eq!(expired.code(), Some("MG-1212"));
    let expected = RollbackError::Expired {
        manifest_id: id('1').as_str().to_owned(),
        readable_until: "2026-11-22T23:15:14.000Z".to_owned(),
    };
    assert_eq!(expired, expected);
    let before = Timestamp::from_unix_nanos(1_795_389_313_999_999_999);
    assert!(found(&files, before).is_ok());
}

#[test]
fn mg_req_1224_a_gold_no_release_reads_is_refused() {
    let none = project(&[("code/project.toml", "name = \"shop\"\n")]);
    let cloud = project(&[(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\ndata = \"s3://gold\"\n",
    )]);
    let unreadable = found(&cloud, NOW).unwrap_err();
    assert_eq!(unreadable.code(), None);
    assert_eq!(
        unreadable.to_string(),
        "the manifests of the environment `prod` cannot be used: the manifests of a store \
         whose data is in an object store cannot be read by this release"
    );
    assert_eq!(found(&none, NOW).unwrap_err().code(), Some("MG-1206"));
}
