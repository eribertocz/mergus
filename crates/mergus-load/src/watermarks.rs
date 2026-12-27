//! The last `watermark_after` of raw tables in the load registry (MG-REQ-0514), as `mergus
//! why` prints them (MG-REQ-0740.2).

use mergus_contracts::{Text, Told};
use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_ops::RawTable;

use crate::inputs::{Registries, catalog_connection};
use crate::{TriggerCheck, open_ops};

/// The last `watermark_after` of each of `tables` in the load registry of the ops zone that
/// `reader` reads at its latest version, where its next load starts (MG-REQ-0514.2); a table
/// with no load, or whose last load has no watermark, is not in it. A project with no ops
/// zone, or whose ops zone was never committed, has none.
///
/// # Errors
///
/// Fails with what is wrong when the ops zone or its registry cannot be read.
pub fn last_watermarks(
    reader: &TriggerCheck<'_>,
    tables: &BTreeSet<RawTable>,
) -> Result<BTreeMap<RawTable, String>, Text> {
    let mut found = BTreeMap::new();
    if tables.is_empty() {
        return Ok(found);
    }
    let Some(zone) = zone_storage(reader.configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Ops)
    else {
        return Ok(found);
    };
    let secret = catalog_connection(&zone, reader.secrets, reader.files, reader.root)
        .map_err(|error| error.text())?;
    let value = secret
        .as_ref()
        .map(mergus_security::ExposeSecret::expose_secret);
    let ops = open_ops(
        reader.database,
        reader.files,
        &zone,
        reader.root,
        value,
        std::sync::Arc::clone(&reader.secrets.clock),
    )
    .map_err(|error| error.text())?;
    let Some(version) = ops.latest().map_err(|error| error.text())? else {
        return Ok(found);
    };
    let registries = Registries::of(tables.clone());
    for (source, table) in tables {
        let loads = registries
            .loads((&ops, &version), (source, table))
            .map_err(|error| error.text())?;
        if let Some(watermark) = loads.last.and_then(|last| last.watermark_after) {
            found.insert((source.clone(), table.clone()), watermark);
        }
    }
    Ok(found)
}
