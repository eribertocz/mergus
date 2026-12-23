//! The sections of `mergus diff` computed from the two manifests and their documents alone:
//! models, schema, tests and cost (MG-REQ-1221.2, .3, .6, .7).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_diff_v1::{
    Column, ColumnChange, ColumnChangeChange, Cost, Model, ModelClass, Test,
};
use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_contracts::names::catalog::{LOGICAL_TYPE, NAME};
use serde_json::Value;

use super::Compared;
use super::ops::OpsRuns;
use crate::change::{columns, nullable};
use crate::{ChangeClass, ManifestSchema, change_classes};

/// Each model whose definition differs between `older` and `newer`, with its class, or that
/// only one names, `added` or `removed`, sorted by name (MG-REQ-1221.2).
pub(super) fn models(older: &Compared, newer: &Compared) -> Vec<Model> {
    let mut classes: BTreeMap<String, ModelClass> =
        change_classes(manifest(older), manifest(newer))
            .into_iter()
            .map(|(name, class)| {
                let class = match class {
                    ChangeClass::Compatible => ModelClass::Compatible,
                    ChangeClass::Breaking => ModelClass::Breaking,
                };
                (name, class)
            })
            .collect();
    let names = |compared: &Compared| -> BTreeSet<String> {
        compared
            .manifest
            .tables
            .iter()
            .map(|table| table.name.clone())
            .collect()
    };
    let (before, after) = (names(older), names(newer));
    for name in after.difference(&before) {
        classes.insert(name.clone(), ModelClass::Added);
    }
    for name in before.difference(&after) {
        classes.insert(name.clone(), ModelClass::Removed);
    }
    classes
        .into_iter()
        .map(|(name, class)| Model { name, class })
        .collect()
}

/// The tables of `compared` and its `catalog_schema` document.
fn manifest(compared: &Compared) -> ManifestSchema<'_> {
    ManifestSchema {
        tables: &compared.manifest.tables,
        schema: &compared.schema,
    }
}

/// Each column of each table of `models` added, removed, or whose logical type or
/// nullability changed between the `catalog_schema` documents of `older` and `newer`, sorted
/// by table then column (MG-REQ-1221.3).
pub(super) fn schema(older: &Compared, newer: &Compared, models: &[Model]) -> Vec<ColumnChange> {
    let mut changes = Vec::new();
    for model in models {
        let before = described(&older.schema, &model.name);
        let after = described(&newer.schema, &model.name);
        let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
        for column in names {
            let (from, to) = (before.get(column).cloned(), after.get(column).cloned());
            let change = match (&from, &to) {
                (None, Some(_)) => ColumnChangeChange::Added,
                (Some(_), None) => ColumnChangeChange::Removed,
                (Some(from), Some(to)) if from != to => ColumnChangeChange::Changed,
                _ => continue,
            };
            changes.push(ColumnChange {
                table: model.name.clone(),
                column: column.clone(),
                change,
                from,
                to,
            });
        }
    }
    changes
}

/// The logical type and nullability of each column of the relation `table` of `schema`, by
/// name.
fn described(schema: &Value, table: &str) -> BTreeMap<String, Column> {
    columns(schema, table)
        .into_iter()
        .filter_map(|column| {
            let name = column.get(NAME)?.as_str()?.to_owned();
            let logical_type = column
                .get(LOGICAL_TYPE)
                .map(canonical_json)
                .unwrap_or_default();
            Some((
                name,
                Column {
                    logical_type,
                    nullable: nullable(column),
                },
            ))
        })
        .collect()
}

/// Each test of each model of `models`, with its status in the run that published each
/// manifest, sorted by model then test (MG-REQ-1221.6). `owners` gives the model of a
/// table, which the `ops.quality` rows name.
pub(super) fn tests(
    models: &[Model],
    owners: &BTreeMap<String, String>,
    runs: &OpsRuns,
) -> Vec<Test> {
    let mut tests: BTreeMap<(&str, &str), Test> = BTreeMap::new();
    for model in models {
        let owner = owners.get(&model.name).unwrap_or(&model.name);
        let sides = [(&runs.from_quality, false), (&runs.to_quality, true)];
        for (quality, is_to) in sides {
            for ((_, test), status) in quality.iter().filter(|((name, _), _)| name == owner) {
                let found = tests
                    .entry((model.name.as_str(), test.as_str()))
                    .or_insert_with(|| Test {
                        model: model.name.clone(),
                        test: test.clone(),
                        from_status: None,
                        to_status: None,
                    });
                if is_to {
                    found.to_status = Some(status.clone());
                } else {
                    found.from_status = Some(status.clone());
                }
            }
        }
    }
    tests.into_values().collect()
}

/// The tables of `newer` that `older` shares, same physical table and pin, the count of the
/// others, and the sum of the `duration_ms` of their steps in the run that published
/// `newer` (MG-REQ-1221.7).
pub(super) fn cost(
    older: &Compared,
    newer: &Compared,
    owners: &BTreeMap<String, String>,
    runs: &OpsRuns,
) -> Cost {
    let (shared, others): (Vec<&Table>, Vec<&Table>) =
        newer.manifest.tables.iter().partition(|table| {
            older
                .manifest
                .tables
                .iter()
                .any(|old| old.physical == table.physical && old.pin == table.pin)
        });
    let rebuilt: BTreeSet<&String> = others
        .iter()
        .map(|table| owners.get(&table.name).unwrap_or(&table.name))
        .collect();
    let duration_ms = runs
        .to_durations
        .iter()
        .filter(|(model, _)| rebuilt.contains(model))
        .map(|(_, duration)| *duration)
        .sum();
    Cost {
        shared: count(shared.len()),
        others: count(others.len()),
        duration_ms,
    }
}

/// `length` as a contract integer.
fn count(length: usize) -> i64 {
    i64::try_from(length).unwrap_or(i64::MAX)
}
