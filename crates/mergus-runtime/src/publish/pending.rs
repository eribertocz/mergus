//! Before step 2 of stage 6: the pending record of the run, and the restore of the tables a
//! failed run committed without moving the pointer, so its rows never reach a later
//! publication (MG-REQ-0902.1 to MG-REQ-0902.4).

use std::collections::BTreeSet;
use std::sync::Arc;

use arrow::array::RecordBatchIterator;
use arrow::datatypes::Schema;
use mergus_adapter::{AdapterError, BatchStream, StorageAdapter, WriteMode};
use mergus_catalog::{CatalogError, Pending};
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;

use super::error::{PublicationStep, PublishError};
use super::manifest::Previous;
use super::stage::{GoldTable, Stage6};

/// Reads the pending record a failed run left, writes this run's record, then writes back
/// each table that record lists as `previous` pins it, or with no rows when `previous` does
/// not pin it. The writes join the commit of step 2. Returns the physical names of the
/// restored tables, which count as written (MG-REQ-0142.1).
///
/// This run's record lists the tables at level A it writes and the restored ones: in 0.5,
/// level A is the only level whose adapter Mergus writes (MG-REQ-0902.4).
pub(super) fn restore(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    tables: &[GoldTable],
    levels: &[TableLevel],
    previous: Option<&Previous>,
) -> Result<BTreeSet<String>, PublishError> {
    let restored: BTreeSet<String> = stage
        .catalog
        .pending(stage.environment)
        .map_err(catalog)?
        .map(|record| record.tables.into_iter().collect())
        .unwrap_or_default();
    let own = tables
        .iter()
        .zip(levels)
        .filter(|(table, level)| table.write.is_some() && **level == TableLevel::A)
        .map(|(table, _)| table.entry.physical.clone());
    let record = Pending::new(
        stage.run_id,
        previous.map(Previous::id),
        own.chain(restored.iter().cloned()),
    );
    stage
        .catalog
        .write_pending(stage.clock, stage.environment, &record)
        .map_err(catalog)?;
    for table in &restored {
        let data = match previous.and_then(|previous| previous.pinned(table)) {
            Some(version) => gold.read_at(table, &version).map_err(adapter)?,
            None => empty(),
        };
        gold.write(table, WriteMode::Replace, data)
            .map_err(adapter)?;
    }
    Ok(restored)
}

/// A stream of no rows.
fn empty() -> BatchStream {
    Box::new(RecordBatchIterator::new(
        Vec::new(),
        Arc::new(Schema::empty()),
    ))
}

fn catalog(source: CatalogError) -> PublishError {
    PublishError::Catalog {
        step: PublicationStep::Commit,
        source,
    }
}

fn adapter(error: AdapterError) -> PublishError {
    PublishError::Gold {
        step: PublicationStep::Commit,
        message: error.to_string(),
    }
}
