//! INV-01 asserted at runtime (MG-REQ-0140): the pointer moves only to a manifest that is
//! complete and whose data was committed. A violation stops the publication before the
//! manifest is written, and is reported as an internal error (`architecture/invariants.md`).

use std::collections::BTreeSet;

use mergus_adapter::VersionRef;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind, Table, TableLevel};

use super::error::PublishError;

/// The invariant this module asserts, as its errors name it.
const INV_01: &str = "INV-01";

/// Checks that `manifest` is complete for the publication of `expected`, the logical names
/// of the tables of the plan in order, at the committed `version`: it has one entry per
/// table of the plan, every table is read at `version`, or, for one of `copied` from another
/// gold, at the snapshot its entry pins (MG-REQ-1202.1), and every catalog at the version of
/// each of its tables (MG-REQ-0258.4). Its validity against the schema is checked when it is
/// sealed.
///
/// # Errors
///
/// Fails with [`PublishError::Invariant`] when it is not.
pub(super) fn check_complete(
    manifest: &MergusManifest,
    (expected, copied): (&[String], &BTreeSet<String>),
    version: &VersionRef,
) -> Result<(), PublishError> {
    let names: Vec<&str> = manifest
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    if names != expected {
        return Err(broken(format!(
            "the manifest has the tables {names:?}, the plan {expected:?}"
        )));
    }
    let held = |table: &Table| match table.pin.snapshot_id.clone() {
        Some(pinned) if copied.contains(&table.name) => pinned,
        _ => version.as_str().to_owned(),
    };
    let mut tables = manifest.tables.iter();
    if let Some(table) = tables.find(|table| !read_at(table, Some(&held(table)))) {
        return Err(broken(format!(
            "the table `{}` is not read at the committed version `{}`",
            table.name,
            held(table)
        )));
    }
    for catalog in &manifest.catalogs {
        let tables = manifest.tables.iter();
        let mut tables = tables.filter(|table| table.location == catalog.location);
        let expected = tables.clone().next().map(held);
        if expected.is_none() || !tables.all(|table| held(table) == catalog.snapshot_id) {
            return Err(broken(format!(
                "the catalog `{}` is not read at the committed version `{}`",
                catalog.location,
                expected.as_deref().unwrap_or(version.as_str())
            )));
        }
    }
    Ok(())
}

/// Whether `table` is read at `committed`: pinned there, or live at level F, with its
/// `data_version` there at a versioned level.
fn read_at(table: &Table, committed: Option<&str>) -> bool {
    let pinned = [&table.pin.snapshot_id, &table.pin.version]
        .into_iter()
        .find_map(Option::as_deref);
    let pin_holds = if table.level == TableLevel::F {
        table.pin.kind == PinKind::Live
    } else {
        table.pin.kind != PinKind::Live && pinned == committed
    };
    let versioned = matches!(
        table.level,
        TableLevel::A | TableLevel::AExt | TableLevel::B
    );
    pin_holds && table.data_version.as_deref() == committed.filter(|_| versioned)
}

fn broken(reason: String) -> PublishError {
    PublishError::Invariant {
        invariant: INV_01,
        reason,
    }
}
