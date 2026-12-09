//! The `aggregate_build` of a summary's relation in `catalog_state` (MG-REQ-0237.8), and what
//! a new publication reads back from the previous state: the builds it carries over
//! (MG-REQ-0237.4) and the period tokens of its partitioned relations (MG-REQ-0213).

use std::collections::BTreeMap;

use mergus_contracts::names::catalog::{
    DEFINITION_HASH, PARTITIONS, PERIOD, RELATIONS, SNAPSHOT, SOURCE, VERSION, VERSIONS,
};
use serde_json::{Value, json};

use super::schema::token;
use super::state::PeriodVersion;

/// The key of a summary's build in its relation.
const AGGREGATE_BUILD: &str = "aggregate_build";

/// The time zone periods are truncated in (MG-REQ-0237.2).
pub const AGGREGATE_TIME_ZONE: &str = "UTC";

/// The build of one summary, as its relation in `catalog_state` carries it (MG-REQ-0237.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AggregateBuild<'a> {
    /// The `definition_hash` of the summary's check, for the build and for its check.
    pub definition_hash: &'a str,
    /// The earliest period at the coverage grain, in its canonical form.
    pub coverage_from: &'a str,
    /// The latest period at the coverage grain, in its canonical form.
    pub coverage_to: &'a str,
    /// Every period of the base's `partitions`, with its token, as the state lists them: both
    /// `built_from` and `integrity_check.verified`.
    pub built_from: &'a [PeriodVersion],
    /// Whether the summary's check returned zero rows.
    pub passed: bool,
}

/// The `aggregate_build` of `build`, whose tokens take `origin`, with `time_zone` `UTC`.
#[must_use]
pub fn aggregate_build(origin: &str, build: &AggregateBuild<'_>) -> Value {
    let periods: Vec<Value> = build
        .built_from
        .iter()
        .map(|version| json!({PERIOD: version.period, VERSION: token(origin, &version.token)}))
        .collect();
    json!({
        DEFINITION_HASH: build.definition_hash,
        "coverage": {"from": build.coverage_from, "to": build.coverage_to},
        "built_from": periods,
        "integrity_check": {
            "status": if build.passed { "passed" } else { "failed" },
            DEFINITION_HASH: build.definition_hash,
            "verified": periods,
        },
        "time_zone": AGGREGATE_TIME_ZONE,
    })
}

/// Gives each relation of `state` named in `builds` its `aggregate_build` in place of its
/// `version` (MG-REQ-0237.8): a relation carries exactly one of them.
pub fn add_aggregate_builds(state: &mut Value, builds: &BTreeMap<String, Value>) {
    let relations = state.get_mut(RELATIONS).and_then(Value::as_array_mut);
    for relation in relations.into_iter().flatten() {
        let name = relation
            .get(SOURCE)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(build) = builds.get(name).cloned() else {
            continue;
        };
        if let Some(object) = relation.as_object_mut() {
            object.remove(VERSION);
            object.remove(PARTITIONS);
            object.insert(AGGREGATE_BUILD.to_owned(), build);
        }
    }
}

/// The `aggregate_build` of each relation of `state` that carries one, by `source`.
#[must_use]
pub fn aggregate_builds(state: &Value) -> BTreeMap<String, Value> {
    relations(state)
        .filter_map(|(name, relation)| Some((name, relation.get(AGGREGATE_BUILD)?.clone())))
        .collect()
}

/// The `definition_hash` of an `aggregate_build`.
#[must_use]
pub fn build_definition(build: &Value) -> Option<&str> {
    build.get(DEFINITION_HASH).and_then(Value::as_str)
}

/// The period tokens of each partitioned relation of `state`, by `source`: the snapshot of
/// each period's version.
#[must_use]
pub fn partition_versions(state: &Value) -> BTreeMap<String, Vec<PeriodVersion>> {
    relations(state)
        .filter_map(|(name, relation)| {
            let versions = relation.get(PARTITIONS)?.get(VERSIONS)?.as_array()?;
            let versions = versions
                .iter()
                .filter_map(|version| {
                    Some(PeriodVersion {
                        period: version.get(PERIOD)?.as_str()?.to_owned(),
                        token: version.get(VERSION)?.get(SNAPSHOT)?.as_str()?.to_owned(),
                    })
                })
                .collect();
            Some((name, versions))
        })
        .collect()
}

/// The relations of `state`, with their `source`.
fn relations(state: &Value) -> impl Iterator<Item = (String, &Value)> {
    state
        .get(RELATIONS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|relation| {
            let name = relation.get(SOURCE)?.as_str()?.to_owned();
            Some((name, relation))
        })
}
