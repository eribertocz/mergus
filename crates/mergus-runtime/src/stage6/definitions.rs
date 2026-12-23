//! A physical table holds one definition (MG-REQ-1201.4): before anything is written, no
//! earlier manifest of the environment may map a physical table this publication writes to
//! another definition.

use std::collections::{BTreeMap, BTreeSet};

use mergus_catalog::{CatalogStore, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;

use super::failed;
use super::tables::Tables;
use crate::{PublicationStep, PublishError};

/// The code of a physical table that an earlier manifest maps to another definition
/// (MG-REQ-1201.4).
pub(super) const DEFINITION_CONFLICT: &str = "MG-1204";

/// The code of a defect of Mergus, here a manifest of the chain that is not one.
const INTERNAL: &str = "MG-1304";

/// Checks the tables written by `tables` against every manifest of `environment` in
/// `catalog`, from the latest back to the first.
///
/// # Errors
///
/// Fails with an `MG-1204` failure of step 1, naming the model, the physical table and both
/// definitions, for the first conflict found; with the code of the catalog store, `MG-0902`
/// for a file, when a manifest of the chain cannot be read; and with an `MG-1304` failure
/// when it is not a manifest.
pub(super) fn check_definitions(
    catalog: &CatalogStore<'_>,
    environment: &str,
    tables: &Tables,
) -> Result<(), PublishError> {
    let written: BTreeMap<&str, (&str, &str)> = tables
        .planned
        .iter()
        .filter(|table| table.rows.is_some())
        .map(|table| {
            let named = (table.model.as_str(), table.definition.as_str());
            (table.physical.as_str(), named)
        })
        .collect();
    if written.is_empty() {
        return Ok(());
    }
    let unreadable =
        |reason: String| failed(PublicationStep::Tests, "manifest chain", INTERNAL, reason);
    let mut seen = BTreeSet::new();
    let mut next = catalog
        .latest(environment)
        .map_err(PublishError::catalog(PublicationStep::Tests))?;
    while let Some(id) = next {
        if !seen.insert(id.clone()) {
            break;
        }
        let bytes = catalog
            .read_manifest(&id)
            .map_err(PublishError::catalog(PublicationStep::Tests))?;
        let manifest: MergusManifest = serde_json::from_slice(&bytes)
            .map_err(|error| unreadable(format!("the manifest `{id}`: {error}")))?;
        conflict(&manifest, &written)?;
        next = match manifest.previous_manifest_id.as_deref() {
            None => None,
            Some(text) => Some(ManifestId::parse(text).ok_or_else(|| {
                unreadable(format!("the manifest `{id}` names no previous manifest"))
            })?),
        };
    }
    Ok(())
}

/// The `MG-1204` failure of the first entry of `manifest` that maps a physical table of
/// `written` to another definition.
fn conflict(
    manifest: &MergusManifest,
    written: &BTreeMap<&str, (&str, &str)>,
) -> Result<(), PublishError> {
    for entry in &manifest.tables {
        let (Some((model, definition)), Some(other)) = (
            written.get(entry.physical.as_str()),
            entry.definition.as_deref(),
        ) else {
            continue;
        };
        if other != *definition {
            return Err(failed(
                PublicationStep::Tests,
                model,
                DEFINITION_CONFLICT,
                format!(
                    "model `{model}` would write the physical table `{}` with the definition \
                     `{definition}`, which the manifest `{}` maps to the definition `{other}`; \
                     nothing was written",
                    entry.physical, manifest.manifest_id
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;
    use std::sync::Arc;

    use arrow::datatypes::Schema;
    use mergus_catalog::{CatalogStore, ManifestId};
    use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
    use mergus_ports::FileSystem;
    use mergus_sim::SimFileSystem;

    use super::{check_definitions, conflict};
    use crate::stage6::candidate::Rows;
    use crate::stage6::tables::{PlanTable, Tables};

    /// A manifest whose one table `gold.orders`, stored as `physical`, has `definition`.
    fn manifest(physical: &str, definition: Option<&str>) -> MergusManifest {
        let mut value = serde_json::json!({
            "contract": "mergus_manifest", "contract_version": 1,
            "manifest_id": "mfs_01", "environment": "prod", "published_at": "2026-12-01T00:00:00Z",
            "run_id": "run_01", "mergus_version": "0.7.0", "model_hash": "0",
            "schema_document_id": {"origin": "o", "snapshot": "1"},
            "state_document_id": {"origin": "o", "snapshot": "1"},
            "readable_until": "2026-12-08T00:00:00Z", "catalogs": [], "hash": "sha256:0",
            "tables": [{
                "name": "gold.orders", "physical": physical, "level": "C",
                "engine": "ducklake", "location": "/gold/data/", "encrypted": false,
                "live": false, "freshness": {},
                "pin": {"kind": "ducklake_snapshot", "snapshot_id": "1"},
                "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
                "health": {"status": "healthy"},
            }],
        });
        if let Some(definition) = definition {
            value["tables"][0]["definition"] = definition.into();
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn mg_req_1201_4_another_definition_of_the_same_table_stops_the_run() {
        let physical = "gold.orders__aaaaaaaa";
        let written = BTreeMap::from([(physical, ("orders", "aaaaaaaa1"))]);
        let error = conflict(&manifest(physical, Some("aaaaaaaa2")), &written).unwrap_err();
        assert_eq!(error.code(), "MG-1204");
        let message = error.to_string();
        assert!(message.contains(physical), "{message}");
        assert!(message.contains("aaaaaaaa2"), "{message}");
        assert!(conflict(&manifest(physical, Some("aaaaaaaa1")), &written).is_ok());
        assert!(conflict(&manifest("gold.orders", None), &written).is_ok());
    }

    /// Every manifest of the environment is read: one that another definition conflicts with,
    /// one that is not stored, and one that is not a manifest.
    #[test]
    fn mg_req_1201_4_each_manifest_of_the_chain_is_checked() {
        let physical = "gold.orders__aaaaaaaa";
        let tables = Tables {
            planned: vec![PlanTable {
                model: "orders".to_owned(),
                name: "gold.orders".to_owned(),
                physical: physical.to_owned(),
                definition: "aaaaaaaa1".to_owned(),
                fingerprint: "f1".to_owned(),
                rows: Some(Rows {
                    schema: Arc::new(Schema::empty()),
                    batches: Vec::new(),
                }),
                previous: None,
                copied: false,
                reused: false,
                elsewhere: false,
            }],
            kept: Vec::new(),
            levels: BTreeMap::new(),
            crossed: BTreeSet::new(),
            lineage: BTreeMap::new(),
        };
        let stored =
            |definition| Some(serde_json::to_vec(&manifest(physical, Some(definition))).unwrap());
        for (bytes, code) in [
            (stored("aaaaaaaa1"), None),
            (stored("aaaaaaaa2"), Some("MG-1204")),
            (Some(b"{}".to_vec()), Some("MG-1304")),
            (None, Some("MG-0902")),
        ] {
            let files = SimFileSystem::new();
            let environment = Path::new("/gold/catalog/envs/prod");
            files.create_dir_all(environment).unwrap();
            let id = ManifestId::parse(&"a1".repeat(16)).unwrap();
            let pointer = serde_json::json!({
                "manifest_id": id.as_str(), "moved_at": "2026-12-01T00:00:00.000Z",
            });
            files
                .write(&environment.join("latest"), pointer.to_string().as_bytes())
                .unwrap();
            let catalog = CatalogStore::local(&files, Path::new("/gold"));
            if let Some(bytes) = bytes {
                catalog.write_manifest(&id, &bytes).unwrap();
            }
            let checked = check_definitions(&catalog, "prod", &tables);
            assert_eq!(checked.err().map(|error| error.code()), code);
        }
    }
}
