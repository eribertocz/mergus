//! The quality each table of a manifest carries (MG-REQ-0819): its own counts, kept from the
//! previous manifest when the run did not recompute it, and a warning inherited from any
//! upstream gold table.

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_manifest_v1::{QualityStatus, Table};
use mergus_quality::propagate;

use super::manifest::Previous;

/// Sets the `quality` of each table of `tables`, computed by the model of the same index of
/// `models`. A table this run did not write, by `written`, keeps its own counts from
/// `previous` (MG-REQ-0819.2). A table is `warned` when its own tests warned or a gold table
/// upstream of it through `lineage`, the direct upstream models of each model, is warned;
/// otherwise `passed` (MG-REQ-0819.1). The counts stay those of the table's own tests.
pub(super) fn qualities(
    lineage: &BTreeMap<String, Vec<String>>,
    models: &[String],
    written: &[bool],
    previous: Option<&Previous>,
    tables: &mut [Table],
) {
    for (table, _) in tables
        .iter_mut()
        .zip(written)
        .filter(|(_, written)| !**written)
    {
        if let Some(kept) = previous.and_then(|previous| previous.quality(&table.name)) {
            table.quality.passed = kept.passed;
            table.quality.warned = kept.warned;
            table.quality.failed = kept.failed;
        }
    }
    let warned: BTreeSet<String> = models
        .iter()
        .zip(tables.iter())
        .filter(|(_, table)| table.quality.warned > 0)
        .map(|(model, _)| model.clone())
        .collect();
    let reached = propagate(lineage, &warned);
    for (model, table) in models.iter().zip(tables.iter_mut()) {
        table.quality.status = if reached.contains(model) {
            QualityStatus::Warned
        } else {
            QualityStatus::Passed
        };
    }
}
