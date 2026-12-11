//! The tables of stage 6 (MG-REQ-0719.1): the gold models of the plan, each at its published
//! name, from its candidate; and every other gold table the current manifest names, kept.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::WriteMode;
use mergus_contracts::generated::mergus_manifest_v1::{
    Freshness, Health, HealthStatus, MergusManifest, Pin, PinKind, Quality, QualityStatus, Table,
    TableLevel,
};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, Storage};
use mergus_ports::{FileSystem, PortError};

use super::candidate::{self, Rows};
use crate::{GoldTable, ReadProject, ZoneStorage, gold_capabilities, plan_levels};

/// The engine of every gold table: the DuckLake adapter.
const ENGINE: &str = "ducklake";

/// One gold model of the plan, with the rows of its candidate when it is written.
pub(super) struct PlanTable {
    /// The model.
    pub(super) model: String,
    /// Its published name, which is also its table in the gold catalog.
    pub(super) name: String,
    /// The rows of its candidate; `None` when this run does not write it.
    pub(super) rows: Option<Rows>,
    /// Its entry in the current manifest.
    pub(super) previous: Option<Table>,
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

/// The tables of the plan of `read` in gold `storage`, given the `previous` manifest. A gold
/// model is written when its step computed it or the previous manifest does not name it.
///
/// # Errors
///
/// Fails when a candidate cannot be read.
pub(super) fn tables(
    files: &dyn FileSystem,
    read: &ReadProject,
    plan: &Plan,
    previous: Option<&MergusManifest>,
) -> Result<Tables, PortError> {
    let planned = planned(files, read, plan, previous)?;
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

/// The gold models of `plan`, each with the rows of its candidate when it is written.
///
/// # Errors
///
/// Fails when a candidate cannot be read.
fn planned(
    files: &dyn FileSystem,
    read: &ReadProject,
    plan: &Plan,
    previous: Option<&MergusManifest>,
) -> Result<Vec<PlanTable>, PortError> {
    let published: BTreeMap<&str, String> = read
        .layout
        .models
        .iter()
        .filter_map(|model| Some((model.name.as_str(), model.published_name()?)))
        .collect();
    let named = |name: &str| previous.and_then(|m| m.tables.iter().find(|t| t.name == name));
    let mut planned = Vec::new();
    for step in &plan.document().steps {
        if plan.storage(&step.model) != Some(Storage::Published) {
            continue;
        }
        let Some(name) = published.get(step.model.as_str()) else {
            continue;
        };
        let previous = named(name).cloned();
        let write = step.action == StepAction::Compute || previous.is_none();
        let rows = if write {
            Some(candidate::read(files, &read.root, &step.fingerprint)?)
        } else {
            None
        };
        planned.push(PlanTable {
            model: step.model.clone(),
            name: name.clone(),
            rows,
            previous,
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

impl Tables {
    /// The columns of each written gold model, from its candidate, by model.
    pub(super) fn columns(&self) -> BTreeMap<String, Vec<String>> {
        self.planned
            .iter()
            .filter_map(|table| Some((table.model.clone(), table.rows.as_ref()?.columns())))
            .collect()
    }

    /// The gold tables of stage 6, in the order planned then kept. The model of a kept table
    /// is its name. Each entry says whether gold is `encrypted` (MG-REQ-1053.1).
    pub(super) fn gold(&self, gold: &ZoneStorage, encrypted: bool) -> Vec<GoldTable> {
        let planned = self.planned.iter().map(|table| {
            let mut entry = table
                .previous
                .clone()
                .unwrap_or_else(|| new_entry(&table.name, gold));
            entry.encrypted = encrypted;
            let write = table.rows.as_ref().map(|rows| {
                entry.row_count = Some(rows.count());
                (WriteMode::Replace, rows.stream())
            });
            GoldTable {
                model: table.model.clone(),
                entry,
                write,
            }
        });
        let kept = self.kept.iter().map(|entry| GoldTable {
            model: entry.name.clone(),
            entry: Table {
                encrypted,
                ..entry.clone()
            },
            write: None,
        });
        planned.chain(kept).collect()
    }
}

/// The manifest entry of the gold table `name`, before stage 6 fills its level, version,
/// token, pin and quality.
fn new_entry(name: &str, gold: &ZoneStorage) -> Table {
    Table {
        name: name.to_owned(),
        physical: name.to_owned(),
        definition: None,
        level: TableLevel::A,
        engine: ENGINE.to_owned(),
        location: gold.data_path.clone(),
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
