//! INV-01 asserted at runtime (MG-REQ-0140): the pointer moves only to a manifest that is
//! complete and whose data was committed. A violation stops the publication before the
//! manifest is written, and is reported as an internal error (`architecture/invariants.md`).

use mergus_contracts::{Text, text};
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
        return Err(broken(text!(
            "publish-other-tables",
            names = format!("{names:?}"),
            expected = format!("{expected:?}")
        )));
    }
    let held = |table: &Table| match table.pin.snapshot_id.clone() {
        Some(pinned) if copied.contains(&table.name) => pinned,
        _ => version.as_str().to_owned(),
    };
    let mut tables = manifest.tables.iter();
    if let Some(table) = tables.find(|table| !read_at(table, Some(&held(table)))) {
        return Err(broken(text!(
            "publish-table-elsewhere",
            table = &table.name,
            version = held(table)
        )));
    }
    for catalog in &manifest.catalogs {
        let tables = manifest.tables.iter();
        let mut tables = tables.filter(|table| table.location == catalog.location);
        let expected = tables.clone().next().map(held);
        if expected.is_none() || !tables.all(|table| held(table) == catalog.snapshot_id) {
            return Err(broken(text!(
                "publish-catalog-elsewhere",
                catalog = &catalog.location,
                version = expected.as_deref().unwrap_or(version.as_str())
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

fn broken(reason: Text) -> PublishError {
    PublishError::Invariant {
        invariant: INV_01,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mergus_adapter::VersionRef;
    use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, TableLevel};
    use serde_json::json;

    use super::check_complete;

    /// A manifest of `a`, in the gold of this run at the snapshot 9, and of `b`, in the gold of
    /// `prod` at 7, which `catalogs[]` says is at `prod`.
    fn manifest(prod: &str) -> MergusManifest {
        let table = |name: &str, location: &str, snapshot: &str| {
            json!({
                "name": name, "physical": name, "level": "B", "engine": "ducklake",
                "location": location, "encrypted": false, "live": false, "freshness": {},
                "data_version": snapshot,
                "pin": {"kind": "ducklake_snapshot", "snapshot_id": snapshot},
                "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
                "health": {"status": "healthy"},
            })
        };
        let catalog = |location: &str, snapshot: &str| json!({"engine": "ducklake", "location": location, "snapshot_id": snapshot});
        serde_json::from_value(json!({
            "contract": "mergus_manifest", "contract_version": 1,
            "manifest_id": "m", "environment": "dev", "published_at": "2026-12-01T00:00:00Z",
            "run_id": "r", "mergus_version": "0.7.0", "model_hash": "0",
            "schema_document_id": {"origin": "o", "snapshot": "1"},
            "state_document_id": {"origin": "o", "snapshot": "1"},
            "readable_until": "2026-12-08T00:00:00Z", "hash": "sha256:0",
            "catalogs": [catalog("/dev/", "9"), catalog("/prod/", prod)],
            "tables": [table("a", "/dev/", "9"), table("b", "/prod/", "7")],
        }))
        .unwrap()
    }

    /// INV-01: only a table copied from another gold is read at another version than the
    /// committed one, and each gold at the version of its tables (MG-REQ-0258.4).
    #[test]
    fn mg_req_1202_1_only_a_copied_table_is_read_at_its_own_pin() {
        let names = ["a".to_owned(), "b".to_owned()];
        let check = |prod: &str, copied: &[&str], version: &str| {
            let copied: BTreeSet<String> = copied.iter().map(|it| (*it).to_owned()).collect();
            let version = VersionRef::new(version.to_owned());
            let checked = check_complete(&manifest(prod), (&names, &copied), &version);
            checked.map_err(|error| error.to_string())
        };
        assert_eq!(check("7", &["b"], "9"), Ok(()));
        for (prod, copied, version, broken) in [
            ("7", &[][..], "9", "the table `b` is not read at"),
            ("7", &["b"][..], "8", "the table `a` is not read at"),
            ("9", &["b"][..], "9", "the catalog `/prod/` is not read at"),
        ] {
            let error = check(prod, copied, version).unwrap_err();
            assert!(error.contains(broken), "{error}");
        }
    }

    /// INV-01: a table without a `data_version` is judged by its pin alone.
    #[test]
    fn mg_req_0140_a_table_pinned_at_another_version_is_broken() {
        let mut manifest = manifest("7");
        manifest.tables.truncate(1);
        manifest.catalogs.truncate(1);
        let table = &mut manifest.tables[0];
        (table.level, table.data_version) = (TableLevel::C, None);
        let check = |manifest: &MergusManifest| {
            let expected = (&["a".to_owned()][..], &BTreeSet::new());
            check_complete(manifest, expected, &VersionRef::new("9".to_owned()))
        };
        assert!(check(&manifest).is_ok());
        manifest.tables[0].pin.snapshot_id = Some("8".to_owned());
        let error = check(&manifest).unwrap_err().to_string();
        assert!(error.contains("the table `a` is not read at"), "{error}");
    }
}
