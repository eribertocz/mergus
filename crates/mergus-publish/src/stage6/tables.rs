//! The tables of stage 6 (MG-REQ-0719.1): the gold models of the plan, each at its published
//! name, from its candidate, in the physical table of its definition (MG-REQ-1201); the
//! entries of the `prod` manifest an environment reuses, copied unchanged (MG-REQ-1202.1);
//! and every other gold table the current manifest names, kept while the project has its model.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_adapter::WriteMode;
use mergus_contracts::generated::mergus_manifest_v1::{
    Freshness, Health, HealthStatus, MergusManifest, Pin, PinKind, Quality, QualityStatus, Table,
    TableLevel,
};
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, Storage, physical_name};
use mergus_ports::{FileSystem, PortError, message};
use mergus_project::ReadProject;

use super::candidate::{self, Rows};
use super::freshness::{self, Members};
use super::place::{Place, ProdGold, crossed, left_out};
use crate::freshness::published_names;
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
    /// The fingerprint of its step, the result the table is to hold (MG-REQ-0712).
    pub(super) fingerprint: String,
    /// The rows of its candidate; `None` when this run does not write it.
    pub(super) rows: Option<Rows>,
    /// Its entry in the current manifest; for a reused model, its entry in the `prod`
    /// manifest.
    pub(super) previous: Option<Table>,
    /// Whether its entry is the `prod` one, copied unchanged (MG-REQ-1202.1).
    pub(super) copied: bool,
    /// Whether its entry is the `prod` one of the same store, pinned at the new
    /// snapshot (MG-REQ-1209.1).
    pub(super) reused: bool,
    /// Whether its table is in the gold of `prod`, not in the one published to.
    pub(super) elsewhere: bool,
}

/// What stage 6 publishes.
#[derive(Default)]
pub(super) struct Tables {
    /// The gold models of the plan, in plan order.
    pub(super) planned: Vec<PlanTable>,
    /// The gold tables of the current manifest that the plan does not compute, kept: those of
    /// the other models of the project, and the summaries.
    pub(super) kept: Vec<Table>,
    /// The level of each table, by model.
    pub(super) levels: BTreeMap<String, TableLevel>,
    /// The tables that are in the gold of `prod` when the current manifest reads them in the one
    /// published to, or the other way round.
    pub(super) crossed: BTreeSet<String>,
    /// The upstream models of each model of the plan.
    pub(super) lineage: BTreeMap<String, Vec<String>>,
}

/// The manifests a publication starts from: the current one of its environment, and the
/// `prod` one an environment other than `prod` reuses (MG-REQ-1203).
pub(super) type Manifests<'m> = (Option<&'m MergusManifest>, Option<&'m MergusManifest>);

/// The manifests a publication starts from, whether its gold is `prod`'s (MG-REQ-1206.2), and
/// the gold of `prod` when it is another one.
pub(super) type Start<'m> = (Manifests<'m>, bool, Option<&'m ProdGold>);

/// The tables of the plan of `read` in gold `storage`, given the `manifests`. A gold model is
/// written when its step computed it, or the previous manifest does not map its name to its
/// physical table and definition (MG-REQ-1201.5) or its table holds another result, that of an
/// earlier run, as after one that failed before it published or a rollback (MG-REQ-0712); a
/// reused one is the `prod` entry.
///
/// # Errors
///
/// Fails when a candidate cannot be read.
pub(super) fn tables(
    results: Kept<'_>,
    read: &ReadProject,
    plan: &Plan,
    start: Start<'_>,
) -> Result<Tables, PortError> {
    let ((previous, _), _, gold) = start;
    let mut planned = planned(results, read, plan, start)?;
    let left = left_out(read, &planned, start);
    planned.extend(left);
    let names: BTreeSet<&str> = planned.iter().map(|t| t.name.as_str()).collect();
    let models = published_names(read);
    let kept: Vec<Table> = previous
        .map(|manifest| manifest.tables.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|table| !names.contains(table.name.as_str()))
        .filter(|table| {
            // A model the project no longer has leaves the publication (MG-REQ-0211.2); a
            // summary has no definition, and no model of the project (MG-REQ-0237).
            table.definition.is_none() || models.contains(table.name.as_str())
        })
        .filter(|table| !gold.is_some_and(|gold| gold.holds(table)))
        .cloned()
        .collect();
    let mut levels = plan_levels(plan, &gold_capabilities());
    for table in planned.iter().filter(|table| table.elsewhere) {
        if let Some(entry) = &table.previous {
            levels.insert(table.model.clone(), entry.level);
        }
    }
    for table in &kept {
        levels.insert(table.name.clone(), table.level);
    }
    let before = previous.map_or(&[][..], |manifest| manifest.tables.as_slice());
    let crossed = crossed(&planned, before, gold);
    let lineage = lineage(plan);
    Ok(Tables {
        planned,
        kept,
        levels,
        crossed,
        lineage,
    })
}

/// One gold model of a plan, before its candidate is read.
pub(super) struct Chosen {
    /// It, without its rows.
    pub(super) table: PlanTable,
    /// Whether this publication writes its candidate.
    pub(super) write: bool,
}

/// The files of the results of a run: those of the project, its work folder, and the file of each
/// result read from elsewhere, by model.
pub(super) type Kept<'k> = (&'k dyn FileSystem, &'k Path, &'k BTreeMap<String, PathBuf>);

/// The failure of a result that `table` is written from and nothing holds.
fn missing(table: &PlanTable) -> PortError {
    PortError::Failed(message!("publish-no-candidate", model = &table.model))
}

/// The gold models of `plan`, each with the rows of its candidate when it is written.
///
/// # Errors
///
/// Fails when a candidate cannot be read.
fn planned(
    (files, work, given): Kept<'_>,
    read: &ReadProject,
    plan: &Plan,
    start: Start<'_>,
) -> Result<Vec<PlanTable>, PortError> {
    let with_rows = |mut chosen: Chosen| {
        if chosen.write {
            let rows = match candidate::read(files, work, &chosen.table.fingerprint)? {
                Some(rows) => rows,
                // The store has it, and not the work folder (MG-REQ-0531.2).
                None => given
                    .get(&chosen.table.model)
                    .ok_or_else(|| missing(&chosen.table))
                    .and_then(|file| candidate::read_file(files, file))?,
            };
            chosen.table.rows = Some(rows);
        }
        Ok(chosen.table)
    };
    let chosen = chosen(read, plan, start).into_iter();
    chosen.map(with_rows).collect()
}

/// The gold models of `plan`, and which of them a publication from the manifests writes. A
/// reused model's `prod` entry is copied unchanged, or, when the gold is `prod`'s, pinned at
/// the new snapshot (MG-REQ-1209.1).
pub(super) fn chosen(
    read: &ReadProject,
    plan: &Plan,
    ((previous, prod), shares_prod, gold): Start<'_>,
) -> Vec<Chosen> {
    let published = published_names(read);
    let named = |manifest: Option<&MergusManifest>, name: &str| {
        manifest.and_then(|m| m.tables.iter().find(|t| t.name == name).cloned())
    };
    let mut found = Vec::new();
    for step in &plan.document().steps {
        if plan.storage(&step.model) != Some(Storage::Published) {
            continue;
        }
        let name = step.model.as_str();
        let Some(definition) = plan.definition(name).filter(|_| published.contains(name)) else {
            continue;
        };
        let physical = physical_name(name, definition);
        let reused = named(prod, name).filter(|_| plan.reused(&step.model));
        let from_prod = reused.is_some();
        let previous = reused.or_else(|| named(previous, name));
        let same = previous.as_ref().is_some_and(|entry| {
            entry.physical == physical
                && entry.definition.as_deref() == Some(definition)
                && entry.fingerprint.as_ref() == Some(&step.fingerprint)
                && !gold.is_some_and(|gold| gold.holds(entry))
        });
        let write = !from_prod && (step.action == StepAction::Compute || !same);
        let table = PlanTable {
            model: step.model.clone(),
            name: name.to_owned(),
            physical,
            definition: definition.to_owned(),
            fingerprint: step.fingerprint.clone(),
            rows: None,
            previous,
            copied: from_prod && !shares_prod,
            reused: from_prod && shares_prod,
            elsewhere: from_prod && !shares_prod && gold.is_some(),
        };
        found.push(Chosen { table, write });
    }
    found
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
    /// Where it is read after this publication: in its own table when it is written, else in
    /// the one of the entry it keeps.
    pub(super) fn place(&self) -> Place<'_> {
        match (&self.rows, &self.previous) {
            (None, Some(entry)) if self.elsewhere => Place::of_prod(entry),
            (None, Some(entry)) => Place::own(&entry.physical),
            _ => Place::own(&self.physical),
        }
    }
}

impl Tables {
    /// Where each gold table is read after this publication, by name.
    pub(super) fn places(&self) -> BTreeMap<&str, Place<'_>> {
        let planned = self.planned.iter().map(|it| (it.name.as_str(), it.place()));
        let kept = self.kept.iter();
        let kept = kept.map(|it| (it.name.as_str(), Place::own(&it.physical)));
        planned.chain(kept).collect()
    }

    /// Where the planned table `name` is read after this publication; the table `name` itself
    /// when no planned table has that name.
    pub(super) fn place<'t>(&'t self, name: &'t str) -> Place<'t> {
        let found = self.planned.iter().find(|table| table.name == name);
        found.map_or_else(|| Place::own(name), PlanTable::place)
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
    /// store (MG-REQ-1209.1).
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
    /// is its name, and the rows of the others are in `files`. Each entry says whether gold is `encrypted` (MG-REQ-1053.1) and, unless
    /// it is copied from another environment's manifest, has the `location` of the gold
    /// catalog (MG-REQ-0254.8) and the `freshness` the project declares (MG-REQ-0259).
    pub(super) fn gold<'f>(
        &self,
        files: &'f dyn FileSystem,
        (location, encrypted): (&str, bool),
        declared: &Members,
    ) -> Vec<GoldTable<'f>> {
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
                entry.fingerprint = Some(table.fingerprint.clone());
                entry.row_count = Some(rows.count);
                (WriteMode::Replace, rows.stream(files))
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

/// The manifest entry of the gold table `name`, in the store at `location`, before
/// stage 6 fills its level, version, token, pin and quality.
fn new_entry(name: &str, location: &str) -> Table {
    Table {
        name: name.to_owned(),
        physical: name.to_owned(),
        definition: None,
        fingerprint: None,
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
        older_inputs: None,
    }
}

#[cfg(test)]
mod tests;
