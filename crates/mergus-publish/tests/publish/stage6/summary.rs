//! MG-REQ-0237: summaries are built only from the checks of kind `summary`, in step 4, after
//! the candidates are written: written with `replace` for the one commit of the publication
//! (MG-REQ-0906), and verified by their checks before it.

use mergus_contracts::Text;
use mergus_contracts::generated::mergus_manifest_v1::{HealthStatus, TableLevel};
use mergus_menura::{Check, CheckKind, SummaryRange};
use mergus_plan::StepFailure;
use mergus_publish::{OmitCause, PublicationStep, SUMMARY_GRAIN, SummaryPlan};

use super::World;
use super::fixture::written;

/// The summary `by_month` of `a`, over January to March 2026.
fn plan(range: bool) -> SummaryPlan {
    let check = Check {
        check_id: "by_month".to_owned(),
        kind: CheckKind::Summary,
        target: "by_month".to_owned(),
        definition_hash: "2".repeat(64),
        sql: "SELECT 1 WHERE FALSE".to_owned(),
        parameters: Vec::new(),
        sources: vec!["a".to_owned(), "by_month".to_owned()],
        build: None,
        coverage_grain: None,
        base: None,
    };
    SummaryPlan {
        check,
        name: "by_month".to_owned(),
        base: "a".to_owned(),
        range: range.then(|| SummaryRange {
            period_from: "2026-01-01".to_owned(),
            period_to: "2026-03-31".to_owned(),
            coverage_from: "2026-01".to_owned(),
            coverage_to: "2026-03".to_owned(),
        }),
        built_from: Vec::new(),
    }
}

// size: one publication and every summary it must hold
#[test]
fn mg_req_0237_summaries_built_from_requirements_only() {
    let mut world = World::new();
    world.checks.summaries = Ok(vec![plan(true)]);
    let published = world.publish(vec![written("a"), written("b")]).unwrap();

    // The build reads the candidates, the summary is written with `replace` beside them and
    // checked, and then the integrity checks run and everything is committed at once.
    let log = world.entries();
    let at = |entry: &str| log.iter().position(|e| e == entry).unwrap();
    assert!(at("write gold.b") < at("build by_month"));
    assert!(at("build by_month") < at("write by_month"));
    assert_eq!(log.iter().filter(|e| *e == "commit").count(), 1);
    assert!(at("write by_month") < at("check by_month"));
    assert!(at("check by_month") < at("integrity"));
    assert!(at("integrity") < at("commit"));
    assert_eq!(
        world.checks.summary_calls,
        [
            "plan next a,b",
            "build by_month next",
            "check by_month next"
        ]
    );
    let summary = world.gold.written.last().unwrap();
    assert_eq!(summary.0, "by_month");
    assert_eq!(summary.1, mergus_adapter::WriteMode::Replace);
    assert_eq!(summary.2, 2);

    // The manifest pins the one version, at which every table changed.
    assert_eq!(published.version.unwrap().as_str(), "1");
    let manifest = world.manifest(&published.manifest_id);
    let names: Vec<&str> = manifest.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["a", "b", "by_month"]);
    let table = |name: &str| manifest.tables.iter().find(|t| t.name == name).unwrap();
    assert_eq!(table("a").data_token.as_deref(), Some("1"));
    let built = table("by_month");
    assert_eq!(built.physical, "by_month");
    assert_eq!(built.data_token.as_deref(), Some("1"));
    assert_eq!(built.data_version.as_deref(), Some("1"));
    assert_eq!(built.row_count, Some(2));
    assert_eq!(built.level, TableLevel::A);
    assert_eq!(
        built.quality.passed + built.quality.warned + built.quality.failed,
        0
    );
    assert_eq!(built.health.status, HealthStatus::Healthy);
    assert!(
        manifest
            .tables
            .iter()
            .all(|t| t.pin.snapshot_id.is_none() || t.pin.snapshot_id.as_deref() == Some("1"))
    );
    assert!(manifest.catalogs.iter().all(|c| c.snapshot_id == "1"));
}

#[test]
fn summary_without_period_is_empty_and_unchecked() {
    let mut world = World::new();
    world.checks.summaries = Ok(vec![plan(false)]);
    world.publish(vec![written("a"), written("b")]).unwrap();
    let summary = world.gold.written.last().unwrap();
    assert_eq!((summary.0.as_str(), summary.2), ("by_month", 0));
    assert!(!world.entries().iter().any(|e| e == "check by_month"));
}

#[test]
fn incomplete_build_writes_nothing() {
    let mut world = World::new();
    world.checks.summaries = Ok(vec![plan(true)]);
    world.checks.build_omitted = Some(OmitCause::Timeout);
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    // The manifest has no entry for it, and a warning names the build.
    assert_eq!(published.version.unwrap().as_str(), "1");
    assert_eq!(world.entries().iter().filter(|e| *e == "commit").count(), 1);
    let manifest = world.manifest(&published.manifest_id);
    assert!(manifest.tables.iter().all(|t| t.name != "by_month"));
    let omitted = &published.omitted[0];
    assert!(omitted.build);
    assert!(
        omitted
            .message()
            .to_string()
            .contains("build of the summary `by_month`")
    );
}

#[test]
fn incomplete_check_keeps_the_new_entry() {
    let mut world = World::new();
    world.checks.summaries = Ok(vec![plan(true)]);
    world.checks.summary_check = Err(OmitCause::Error(Text::verbatim("broken")));
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    let manifest = world.manifest(&published.manifest_id);
    assert!(manifest.tables.iter().any(|t| t.name == "by_month"));
    assert!(!published.omitted[0].build);
}

#[test]
fn failed_summary_check_blocks_only_when_strict() {
    let mut world = World::new();
    world.checks.summaries = Ok(vec![plan(true)]);
    world.checks.summary_check = Ok(3);
    assert!(world.publish(vec![written("a"), written("b")]).is_ok());

    let mut world = World::new();
    world.strict = true;
    world.checks.summaries = Ok(vec![plan(true)]);
    world.checks.summary_check = Ok(3);
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert_eq!(error.step(), Some(PublicationStep::Summaries));
    assert_eq!(error.code(), "MG-0805");
    assert!(world.latest().is_none());
}

#[test]
fn summary_planning_failure_stops_before_the_commit() {
    let mut world = World::new();
    world.checks.summaries = Err(StepFailure {
        rule: None,
        name: "by_month".to_owned(),
        code: Some(SUMMARY_GRAIN),
        message: Text::verbatim("its base `a` has no partitions"),
    });
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert_eq!(error.step(), Some(PublicationStep::Summaries));
    assert_eq!(error.code(), SUMMARY_GRAIN);
    // The codes of MG-REQ-0237.2 and MG-REQ-0237.5.
    assert_eq!(SUMMARY_GRAIN, "MG-0213");
    assert_eq!(mergus_publish::SUMMARY_MEMBER_MISSING, "MG-0212");
    assert!(!world.entries().contains(&"commit".to_owned()));
    assert!(world.latest().is_none());
}
