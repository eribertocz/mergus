//! The `freshness` of each manifest entry (MG-REQ-0259): when the data a table is built from
//! was extracted, and its target as declared.

use std::collections::BTreeMap;

use mergus_catalog::freshness;
use mergus_contracts::generated::mergus_manifest_v1::Freshness;
use mergus_ops::RawTable;
use mergus_ports::Timestamp;
use mergus_project::ReadProject;

use crate::freshness::{Lineage, fresh_text, published_names};
use crate::{PublicationStep, PublishError};

/// The freshness of each gold table of the project, by published name, as if this run wrote
/// it.
pub(super) type Members = BTreeMap<String, Freshness>;

/// The freshness of each gold table of `read` built from raw as the loads of the run left it,
/// where `extracted` is the `_extracted_at` of the newest load of each raw table: the newest
/// one its lineage reads (MG-REQ-0259.1), none for a table that reads no raw table, and its
/// `fresh` target as declared (MG-REQ-0259.2).
///
/// # Errors
///
/// Fails with an internal error for a `fresh` that is not a duration, which stage 1 refuses.
pub(super) fn members(
    read: &ReadProject,
    extracted: &BTreeMap<RawTable, Timestamp>,
    now: Timestamp,
) -> Result<Members, PublishError> {
    let published = published_names(read);
    let lineage = Lineage::new(read);
    let mut members = Members::new();
    for model in &read.models {
        let name = model.options.name.as_str();
        let Some(table) = published.get(name) else {
            continue;
        };
        let newest = lineage
            .raw(name)
            .iter()
            .filter_map(|raw| extracted.get(raw).copied())
            .max();
        let fresh = fresh_text(model);
        let judged = freshness(newest, fresh.as_deref(), now).map_err(|error| {
            super::failed(
                PublicationStep::Commit,
                table,
                super::INTERNAL,
                error.to_string(),
            )
        })?;
        members.insert(table.clone(), judged.freshness);
    }
    Ok(members)
}

/// Sets the `freshness` of an entry published now: its target is the one of `declared`, and
/// its data is that of the run when it is `written`. A table that is not written keeps its
/// rows, so it keeps its `data_as_of`; one the project no longer declares keeps both.
pub(super) fn update(entry: &mut Freshness, declared: Option<&Freshness>, written: bool) {
    let Some(declared) = declared else {
        return;
    };
    entry.fresh.clone_from(&declared.fresh);
    if written {
        entry.data_as_of.clone_from(&declared.data_as_of);
    }
}
