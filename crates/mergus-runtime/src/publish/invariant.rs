//! INV-01 asserted at runtime (MG-REQ-0140): the pointer moves only to a manifest that is
//! complete and whose data was committed. A violation stops the publication before the
//! manifest is written, and is reported as an internal error (`architecture/invariants.md`).

use mergus_adapter::VersionRef;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind, TableLevel};

use super::error::PublishError;

/// The invariant this module asserts, as its errors name it.
const INV_01: &str = "INV-01";

/// Checks that `manifest` is complete for the publication of `expected`, the logical names
/// of the tables of the plan in order, at the committed `version`: it has one entry per
/// table of the plan, and every table and catalog read at a version is read at `version`.
/// Its validity against the schema is checked when it is sealed.
///
/// # Errors
///
/// Fails with [`PublishError::Invariant`] when it is not.
pub(super) fn check_complete(
    manifest: &MergusManifest,
    expected: &[String],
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
    let committed = Some(version.as_str());
    for table in &manifest.tables {
        let live = table.level == TableLevel::F;
        let pinned = [&table.pin.snapshot_id, &table.pin.version]
            .into_iter()
            .find_map(Option::as_deref);
        let pin_holds = if live {
            table.pin.kind == PinKind::Live
        } else {
            table.pin.kind != PinKind::Live && pinned == committed
        };
        let versioned = matches!(
            table.level,
            TableLevel::A | TableLevel::AExt | TableLevel::B
        );
        let version_holds = table.data_version.as_deref() == committed.filter(|_| versioned);
        if !pin_holds || !version_holds {
            return Err(broken(format!(
                "the table `{}` is not read at the committed version `{}`",
                table.name,
                version.as_str()
            )));
        }
    }
    if let Some(catalog) = manifest
        .catalogs
        .iter()
        .find(|catalog| Some(catalog.snapshot_id.as_str()) != committed)
    {
        return Err(broken(format!(
            "the catalog `{}` is not read at the committed version `{}`",
            catalog.location,
            version.as_str()
        )));
    }
    Ok(())
}

fn broken(reason: String) -> PublishError {
    PublishError::Invariant {
        invariant: INV_01,
        reason,
    }
}
