//! The tables of stage 6 (MG-REQ-0719.1): the gold models of the plan, each at its published
//! name, from its candidate, in the physical table of its definition (MG-REQ-1201); the
//! entries of the `prod` manifest an environment reuses, copied unchanged (MG-REQ-1202.1);
//! and every other gold table the current manifest names, kept.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::WriteMode;
use mergus_contracts::generated::mergus_manifest_v1::{
    Freshness, Health, HealthStatus, MergusManifest, Pin, PinKind, Quality, QualityStatus, Table,
    TableLevel,
};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, Storage, physical_name};
use mergus_ports::{FileSystem, PortError};
use mergus_project::ReadProject;

use super::candidate::{self, Rows};
use super::freshness::{self, Members};
use crate::{GoldTable, gold_capabilities, plan_levels};

/// The engine of every gold table: the DuckLake adapter.
const ENGINE: &str = "ducklake";

/// One gold model of the plan, with the rows of its candidate when it is written.
pub(super) struct PlanTable {
    /// The model.
    pub(super) model: String,
    /// Its published name.
    pub(super) name: String,
    /// Its physical table, `<name>__<h>` (MG-REQ-1201.2).
    pub(super) physical: String,
    /// Its definition hash (MG-REQ-1201.1).
    pub(super) definition: String,
    /// The rows of its candidate; `None` when this run does not write it.
    pub(super) rows: Option<Rows>,
    /// Its entry in the current manifest; for a reused model, its entry in the `prod`
    /// manifest.
    pub(super) previous: Option<Table>,
    /// Whether its entry is the `prod` one, copied unchanged (MG-REQ-1202.1).
    pub(super) copied: bool,
    /// Whether its entry is the `prod` one of the same gold store, pinned at the new
    /// snapshot (MG-REQ-1209.1).
    pub(super) reused: bool,
}

/// What stage 6 publishes.
pub(super) struct Tables {
    /// The gold models of the plan, in plan order.
    pub(super) planned: Vec<PlanTable>,
    /// The gold tables of the current manifest that the plan does not compute, kept.
    pub(super) kept: Vec<Table>,
    /// The level of each table, by model.
    pub(super) levels: BTreeMap<String, TableLevel>,
    /// The upstream models of each model of the plan.
    pub(super) lineage: BTreeMap<String, Vec<String>>,
}

/// The manifests a publication starts from: the current one of its environment, and the
/// `prod` one an environment other than `prod` reuses (MG-REQ-1203).
pub(super) type Manifests<'m> = (Option<&'m MergusManifest>, Option<&'m MergusManifest>);

/// The manifests a publication starts from, and whether its gold is `prod`'s
/// (MG-REQ-1206.2).
pub(super) type Start<'m> = (Manifests<'m>, bool);

/// The tables of the plan of `read` in gold `storage`, given the `manifests`. A gold model is
/// written when its step computed it, or the previous manifest does not map its name to its
/// physical table and definition (MG-REQ-1201.5); a reused one is the `prod` entry.
///
/// # Errors
///
/// Fails when a candidate cannot be read.
pub(super) fn tables(
    files: &dyn FileSystem,
    read: &ReadProject,
    plan: &Plan,
    (manifests, shares_prod): Start<'_>,
) -> Result<Tables, PortError> {
    let previous = manifests.0;
    let planned = planned(files, read, plan, (manifests, shares_prod))?;
    let names: BTreeSet<&str> = planned.iter().map(|t| t.name.as_str()).collect();
    let kept: Vec<Table> = previous
        .map(|manifest| manifest.tables.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|table| !names.contains(table.name.as_str()))
        .cloned()
        .collect();
    let mut levels = plan_levels(plan, &gold_capabilities());
    for table in &kept {
        levels.insert(table.name.clone(), table.level);
    }
    let lineage = lineage(plan);
    Ok(Tables {
        planned,
        kept,
        levels,
        lineage,
    })
}

/// The published name of each gold model of `read`, by model.
fn published_names(read: &ReadProject) -> BTreeMap<&str, String> {
    read.layout
        .models
        .iter()
        .filter_map(|model| Some((model.name.as_str(), model.published_name()?)))
        .collect()
}

/// The gold models of `plan`, each with the rows of its candidate when it is written. A
/// reused model's `prod` entry is copied unchanged, or, when the gold is `prod`'s, pinned at
/// the new snapshot (MG-REQ-1209.1).
///
/// # Errors
///
/// Fails when a candidate cannot be read.
fn planned(
    files: &dyn FileSystem,
    read: &ReadProject,
    plan: &Plan,
    ((previous, prod), shares_prod): Start<'_>,
) -> Result<Vec<PlanTable>, PortError> {
    let published = published_names(read);
    let named = |manifest: Option<&MergusManifest>, name: &str| {
        manifest.and_then(|m| m.tables.iter().find(|t| t.name == name).cloned())
    };
    let mut planned = Vec::new();
    for step in &plan.document().steps {
        if plan.storage(&step.model) != Some(Storage::Published) {
            continue;
        }
        let (Some(name), Some(definition)) = (
            published.get(step.model.as_str()),
            plan.definition(&step.model),
        ) else {
            continue;
        };
        let physical = physical_name(name, definition);
        let reused = named(prod, name).filter(|_| plan.reused(&step.model));
        let from_prod = reused.is_some();
        let previous = reused.or_else(|| named(previous, name));
        let same = previous.as_ref().is_some_and(|entry| {
            entry.physical == physical && entry.definition.as_deref() == Some(definition)
        });
        let write = !from_prod && (step.action == StepAction::Compute || !same);
        let rows = write
            .then(|| candidate::read(files, &read.root, &step.fingerprint))
            .transpose()?;
        planned.push(PlanTable {
            model: step.model.clone(),
            name: name.clone(),
            physical,
            definition: definition.to_owned(),
            rows,
            previous,
            copied: from_prod && !shares_prod,
            reused: from_prod && shares_prod,
        });
    }
    Ok(planned)
}

/// The direct upstream models of each model of `plan`.
fn lineage(plan: &Plan) -> BTreeMap<String, Vec<String>> {
    let models: BTreeSet<&str> = plan
        .document()
        .steps
        .iter()
        .map(|step| step.model.as_str())
        .collect();
    plan.document()
        .steps
        .iter()
        .map(|step| {
            let upstream = step
                .inputs
                .iter()
                .filter(|input| models.contains(input.as_str()))
                .cloned()
                .collect();
            (step.model.clone(), upstream)
        })
        .collect()
}

impl PlanTable {
    /// The physical table that holds it after this publication: its own when it is written,
    /// else the one of the entry it keeps.
    pub(super) fn stored(&self) -> &str {
        match (&self.rows, &self.previous) {
            (None, Some(previous)) => &previous.physical,
            _ => &self.physical,
        }
    }
}

impl Tables {
    /// The physical table that holds the planned table `name` after this publication; `name`
    /// itself when no planned table has that name.
    pub(super) fn stored<'t>(&'t self, name: &'t str) -> &'t str {
        self.planned
            .iter()
            .find(|table| table.name == name)
            .map_or(name, PlanTable::stored)
    }

    /// The names of the tables whose entry is copied from the `prod` manifest
    /// (MG-REQ-1202.1).
    pub(super) fn copied(&self) -> BTreeSet<String> {
        self.planned
            .iter()
            .filter(|table| table.copied)
            .map(|table| table.name.clone())
            .collect()
    }

    /// The names of the tables whose entry is copied from the `prod` manifest of the same
    /// gold store (MG-REQ-1209.1).
    pub(super) fn reused(&self) -> BTreeSet<String> {
        self.planned
            .iter()
            .filter(|table| table.reused)
            .map(|table| table.name.clone())
            .collect()
    }

    /// The columns of each written gold model, from its candidate, by model.
    pub(super) fn columns(&self) -> BTreeMap<String, Vec<String>> {
        self.planned
            .iter()
            .filter_map(|table| Some((table.model.clone(), table.rows.as_ref()?.columns())))
            .collect()
    }

    /// The gold tables of stage 6, in the order planned then kept. The model of a kept table
    /// is its name. Each entry says whether gold is `encrypted` (MG-REQ-1053.1) and, unless
    /// it is copied from another environment's manifest, has the `location` of the gold
    /// catalog (MG-REQ-0254.8) and the `freshness` the project declares (MG-REQ-0259).
    pub(super) fn gold(
        &self,
        location: &str,
        encrypted: bool,
        declared: &Members,
    ) -> Vec<GoldTable> {
        let planned = self.planned.iter().map(|table| {
            let mut entry = table
                .previous
                .clone()
                .unwrap_or_else(|| new_entry(&table.name, location));
            if !table.copied {
                entry.encrypted = encrypted;
                location.clone_into(&mut entry.location);
            }
            if !table.copied && !table.reused {
                let declared = declared.get(&table.name);
                freshness::update(&mut entry.freshness, declared, table.rows.is_some());
            }
            let write = table.rows.as_ref().map(|rows| {
                entry.physical.clone_from(&table.physical);
                entry.definition = Some(table.definition.clone());
                entry.row_count = Some(rows.count());
                (WriteMode::Replace, rows.stream())
            });
            GoldTable {
                model: table.model.clone(),
                entry,
                write,
            }
        });
        let kept = self.kept.iter().map(|entry| {
            let mut entry = Table {
                encrypted,
                location: location.to_owned(),
                ..entry.clone()
            };
            let declared = declared.get(&entry.name);
            freshness::update(&mut entry.freshness, declared, false);
            GoldTable {
                model: entry.name.clone(),
                entry,
                write: None,
            }
        });
        planned.chain(kept).collect()
    }
}

/// The manifest entry of the gold table `name`, in the gold catalog at `location`, before
/// stage 6 fills its level, version, token, pin and quality.
fn new_entry(name: &str, location: &str) -> Table {
    Table {
        name: name.to_owned(),
        physical: name.to_owned(),
        definition: None,
        level: TableLevel::A,
        engine: ENGINE.to_owned(),
        location: location.to_owned(),
        encrypted: false,
        data_version: None,
        data_token: None,
        row_count: None,
        live: false,
        freshness: Freshness {
            data_as_of: None,
            fresh: None,
        },
        pin: Pin {
            kind: PinKind::Live,
            snapshot_id: None,
            version: None,
            files: None,
            table: None,
        },
        quality: Quality {
            status: QualityStatus::Passed,
            passed: 0,
            warned: 0,
            failed: 0,
        },
        health: Health {
            status: HealthStatus::Healthy,
            reason: None,
        },
        pii: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An entry at `/before`, not encrypted, of data of `before`, without a target.
    fn entry(name: &str) -> Table {
        let mut entry = new_entry(name, "/before");
        entry.freshness.data_as_of = Some("before".to_owned());
        entry
    }

    /// The gold model `name` of a plan, not written by the run.
    fn planned(name: &str, copied: bool, reused: bool) -> PlanTable {
        PlanTable {
            model: name.to_owned(),
            name: name.to_owned(),
            physical: name.to_owned(),
            definition: String::new(),
            rows: None,
            previous: Some(entry(name)),
            copied,
            reused,
        }
    }

    /// MG-REQ-0259: an entry not written keeps its `data_as_of` and takes the declared target;
    /// one of `prod` keeps both. Only one copied from another gold keeps where it is.
    #[test]
    fn mg_req_0259_only_entries_of_prod_keep_their_target() {
        let tables = Tables {
            planned: vec![
                planned("skipped", false, false),
                planned("copied", true, false),
                planned("reused", false, true),
            ],
            kept: vec![entry("kept"), entry("removed")],
            levels: BTreeMap::new(),
            lineage: BTreeMap::new(),
        };
        let declared = Freshness {
            data_as_of: Some("now".to_owned()),
            fresh: Some("1d".to_owned()),
        };
        let names = ["skipped", "copied", "reused", "kept"];
        let declared: Members = names.map(|name| (name.to_owned(), declared.clone())).into();
        let gold = tables.gold("/gold", true, &declared);
        let found: Vec<_> = gold
            .iter()
            .map(|table| {
                let entry = &table.entry;
                assert!(table.write.is_none());
                assert_eq!(entry.freshness.data_as_of.as_deref(), Some("before"));
                let fresh = entry.freshness.fresh.as_deref();
                let place = (entry.location.as_str(), entry.encrypted);
                (entry.name.as_str(), place, fresh)
            })
            .collect();
        let expected = [
            ("skipped", ("/gold", true), Some("1d")),
            ("copied", ("/before", false), None),
            ("reused", ("/gold", true), None),
            ("kept", ("/gold", true), Some("1d")),
            ("removed", ("/gold", true), None),
        ];
        assert_eq!(found, expected);
    }
}
