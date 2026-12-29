//! The last `watermark_after` of raw tables in the marks of the loads, as `mergus
//! why` prints them (MG-REQ-0740.2).

use mergus_contracts::{Text, Told};
use std::collections::{BTreeMap, BTreeSet};

use mergus_ops::RawTable;

use crate::TriggerCheck;
use crate::inputs::Registries;

/// The last `watermark_after` of each of `tables` in the marks of the loads that
/// `reader` reads at the latest version of the store, where its next load starts; a table
/// with no load, or whose last load has no watermark, is not in it. A project whose store was
/// never written has none.
///
/// # Errors
///
/// Fails with what is wrong when the store cannot be read.
pub fn last_watermarks(
    reader: &TriggerCheck<'_>,
    tables: &BTreeSet<RawTable>,
) -> Result<BTreeMap<RawTable, String>, Text> {
    let mut found = BTreeMap::new();
    if tables.is_empty() {
        return Ok(found);
    }
    let Some(store) = reader.store().map_err(|error| error.text())? else {
        return Ok(found);
    };
    let Some(version) = store.latest().map_err(|error| error.text())? else {
        return Ok(found);
    };
    let registries = Registries::of(tables.clone());
    for (source, table) in tables {
        let loads = registries
            .loads((&store, &version), (source, table))
            .map_err(|error| error.text())?;
        if let Some(watermark) = loads.last.and_then(|last| last.watermark_after) {
            found.insert((source.clone(), table.clone()), watermark);
        }
    }
    Ok(found)
}
