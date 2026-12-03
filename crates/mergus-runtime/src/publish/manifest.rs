//! Step 5 and the manifest of a publication: the level, version, token and pin of each
//! table entry (MG-REQ-0911, MG-REQ-0251), and the members that chain it to its predecessor.

use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_catalog::{
    CatalogStore, ChainError, ManifestId, TableData, data_token, ducklake_catalogs, pin,
    readable_until, rfc3339,
};
use mergus_contracts::generated::mergus_manifest_v1::{
    MergusManifest, Pin, PinKind, Quality, Table, TableLevel,
};
use mergus_ports::Timestamp;

use super::error::{PublicationStep, PublishError};
use super::stage::{Documents, Stage6};

/// The name of the manifest contract.
const CONTRACT: &str = "mergus_manifest";

/// The major version of the manifest contract.
const CONTRACT_VERSION: i64 = 1;

/// The manifest the pointer named before this publication.
pub(super) struct Previous {
    id: ManifestId,
    manifest: MergusManifest,
}

impl Previous {
    /// Its identifier.
    pub(super) fn id(&self) -> &ManifestId {
        &self.id
    }

    /// Whether it names the table stored as `physical`.
    pub(super) fn names(&self, physical: &str) -> bool {
        self.manifest
            .tables
            .iter()
            .any(|table| table.physical == physical)
    }

    /// The version it pins the table stored as `physical` at, `None` when it pins none.
    pub(super) fn pinned(&self, physical: &str) -> Option<VersionRef> {
        self.manifest
            .tables
            .iter()
            .find(|table| table.physical == physical)
            .and_then(|table| table.data_version.as_deref())
            .map(VersionRef::new)
    }

    /// Its `hash`, the `previous_hash` of the new manifest.
    pub(super) fn hash(&self) -> &str {
        &self.manifest.hash
    }

    /// The `quality` of the table `name` in it.
    pub(super) fn quality(&self, name: &str) -> Option<&Quality> {
        self.manifest
            .tables
            .iter()
            .find(|table| table.name == name)
            .map(|table| &table.quality)
    }

    /// The `data_token` of the table `name` in it.
    fn token(&self, name: &str) -> Option<&str> {
        self.manifest
            .tables
            .iter()
            .find(|table| table.name == name)
            .and_then(|table| table.data_token.as_deref())
    }
}

/// Reads the manifest the pointer of `environment` names, `None` when it names none: the
/// manifest the run builds on, read before step 2.
pub(super) fn previous(
    catalog: &CatalogStore<'_>,
    environment: &str,
) -> Result<Option<Previous>, PublishError> {
    let step = PublicationStep::Commit;
    let failed = |source| PublishError::Catalog { step, source };
    let Some(id) = catalog.latest(environment).map_err(failed)? else {
        return Ok(None);
    };
    let bytes = catalog.read_manifest(&id).map_err(failed)?;
    let manifest =
        read_manifest(&id, &bytes).map_err(|source| PublishError::Chain { step, source })?;
    Ok(Some(Previous { id, manifest }))
}

/// Parses the stored manifest `id`.
pub(super) fn read_manifest(id: &ManifestId, bytes: &[u8]) -> Result<MergusManifest, ChainError> {
    serde_json::from_slice(bytes).map_err(|error| ChainError::Malformed {
        manifest_id: id.as_str().to_owned(),
        reason: error.to_string(),
    })
}

/// Step 5: the entry of each table, with its level, its data version and pin at `version`,
/// and its data token: the version for a table this run wrote, the previous token for one it
/// did not (MG-REQ-0251).
pub(super) fn entries(
    gold: &dyn StorageAdapter,
    tables: Vec<(Table, bool)>,
    levels: &[TableLevel],
    version: &VersionRef,
    previous: Option<&Previous>,
    publication: &ManifestId,
) -> Result<Vec<Table>, PublishError> {
    tables
        .into_iter()
        .zip(levels)
        .map(|((mut table, written), level)| {
            let kept = previous.and_then(|previous| previous.token(&table.name));
            let data = match (*level, written, kept) {
                (TableLevel::F, _, _) => TableData::Live,
                (TableLevel::C | TableLevel::CPlus, true, _) => TableData::Written,
                (TableLevel::C | TableLevel::CPlus, false, Some(token)) => TableData::Kept(token),
                (_, true, _) => TableData::ChangedAt(version.as_str()),
                (_, false, Some(token)) => TableData::ChangedAt(token),
                (_, false, None) => {
                    return Err(PublishError::NoToken {
                        table: table.name.clone(),
                    });
                }
            };
            table.data_token = data_token(*level, data, publication)?;
            table.data_version = versioned(*level).then(|| version.as_str().to_owned());
            table.pin = table_pin(gold, &table, *level, version)?;
            table.level = *level;
            Ok(table)
        })
        .collect()
}

/// Whether a table at `level` is read at a native version (MG-REQ-0253.7).
fn versioned(level: TableLevel) -> bool {
    matches!(level, TableLevel::A | TableLevel::AExt | TableLevel::B)
}

/// The pin of `table` at `version`: the recipe of the gold adapter, or `live` at level F.
fn table_pin(
    gold: &dyn StorageAdapter,
    table: &Table,
    level: TableLevel,
    version: &VersionRef,
) -> Result<Pin, PublishError> {
    if level == TableLevel::F {
        return Ok(Pin {
            kind: PinKind::Live,
            snapshot_id: None,
            version: None,
            files: None,
            table: None,
        });
    }
    let recipe = gold
        .pin_recipe(&table.physical, version)
        .map_err(|error| PublishError::Gold {
            step: PublicationStep::Tokens,
            message: error.to_string(),
        })?;
    Ok(pin(&recipe)?)
}

/// The manifest of the publication `id`, published at `now`, before it is sealed.
pub(super) fn manifest(
    stage: &Stage6<'_>,
    id: &ManifestId,
    previous: Option<&Previous>,
    documents: &Documents,
    tables: Vec<Table>,
    now: Timestamp,
) -> Result<MergusManifest, PublishError> {
    Ok(MergusManifest {
        contract: CONTRACT.to_owned(),
        contract_version: CONTRACT_VERSION,
        manifest_id: id.as_str().to_owned(),
        environment: stage.environment.to_owned(),
        previous_manifest_id: previous.map(|previous| previous.id.as_str().to_owned()),
        schema_document_id: documents.schema_document_id.clone(),
        state_document_id: documents.state_document_id.clone(),
        published_at: rfc3339(now),
        readable_until: rfc3339(readable_until(now, stage.rollback_window)),
        catalogs: ducklake_catalogs(&tables)?,
        tables,
        model_hash: documents.model_hash.clone(),
        run_id: stage.run_id.to_owned(),
        mergus_version: stage.mergus_version.to_owned(),
        previous_hash: None,
        hash: String::new(),
    })
}
