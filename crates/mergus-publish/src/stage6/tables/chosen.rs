//! Which gold models a publication writes, and which keep the entry they have.

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, Storage, physical_name};
use mergus_project::ReadProject;

use crate::freshness::published_names;

use super::{PlanTable, Start};

/// One gold model of a plan, before its candidate is read.
pub(in crate::stage6) struct Chosen {
    /// It, without its rows.
    pub(in crate::stage6) table: PlanTable,
    /// Whether this publication writes its candidate.
    pub(in crate::stage6) write: bool,
}

/// The gold models of `plan`, and which of them a publication from the manifests writes. A
/// reused model's `prod` entry is copied unchanged, or, when the gold is `prod`'s, pinned at
/// the new snapshot (MG-REQ-1209.1).
pub(in crate::stage6) fn chosen(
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
