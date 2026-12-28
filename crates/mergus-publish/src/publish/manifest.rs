//! Step 5 and the manifest of a publication: the level, version, token and pin of each
//! table entry (MG-REQ-0911, MG-REQ-0251), and the members that chain it to its predecessor.

use mergus_contracts::{Text, text};
use std::collections::BTreeSet;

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

/// The major version of the manifest of a publication with a semantic model.
const CONTRACT_VERSION: i64 = 1;

/// The major version of the manifest of a publication without one, which has no `model_hash`
/// (MG-REQ-0220).
const WITHOUT_METRICS: i64 = 2;

/// The manifest the pointer named before this publication, read once before step 1: every
/// table the run keeps, the new manifest's chain and the base of its documents come from it
/// (MG-REQ-0905.5).
#[derive(Clone, Debug, PartialEq)]
pub struct Previous {
    id: ManifestId,
    manifest: MergusManifest,
    /// The location of another gold it copied tables from; see [`Self::beside`].
    beside: Option<String>,
}

impl Previous {
    /// Reads the manifest the pointer of `environment` names in `catalog`, `None` when it
    /// names none.
    ///
    /// # Errors
    ///
    /// Fails with [`PublishError::Catalog`] when the pointer or the manifest cannot be read,
    /// and with [`PublishError::Chain`] when the manifest is malformed.
    pub fn read(
        catalog: &CatalogStore<'_>,
        environment: &str,
    ) -> Result<Option<Self>, PublishError> {
        let step = PublicationStep::Tests;
        let Some(id) = catalog
            .latest(environment)
            .map_err(PublishError::catalog(step))?
        else {
            return Ok(None);
        };
        let bytes = catalog
            .read_manifest(&id)
            .map_err(PublishError::catalog(step))?;
        let manifest = read_manifest(&id, &bytes).map_err(PublishError::chain(step))?;
        Ok(Some(Self {
            id,
            manifest,
            beside: None,
        }))
    }

    /// Its identifier.
    #[must_use]
    pub fn id(&self) -> &ManifestId {
        &self.id
    }

    /// The manifest.
    #[must_use]
    pub fn manifest(&self) -> &MergusManifest {
        &self.manifest
    }

    /// Whether it names the table stored as `physical`.
    pub(super) fn names(&self, physical: &str) -> bool {
        self.manifest
            .tables
            .iter()
            .any(|table| table.physical == physical)
    }

    /// It, once `place` gave its tables the place their gold has today (MG-REQ-0530.2). Its hash
    /// stays that of the published document.
    pub(crate) fn with_places(mut self, place: impl FnOnce(&mut MergusManifest)) -> Self {
        place(&mut self.manifest);
        self
    }

    /// It, for a publication into a gold other than the one of `prod` at `location`: a table it
    /// copied from there is none of the gold published to.
    pub(crate) fn beside(mut self, location: Option<String>) -> Self {
        self.beside = location;
        self
    }

    /// The version it pins the table stored as `physical` at, `None` when it pins none in the
    /// gold published to.
    pub(super) fn pinned(&self, physical: &str) -> Option<VersionRef> {
        self.manifest
            .tables
            .iter()
            .filter(|table| self.beside.as_ref() != Some(&table.location))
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

/// Parses the stored manifest `id`.
pub(super) fn read_manifest(id: &ManifestId, bytes: &[u8]) -> Result<MergusManifest, ChainError> {
    serde_json::from_slice(bytes).map_err(|error| ChainError::Malformed {
        manifest_id: id.as_str().to_owned(),
        reason: Text::verbatim(error.to_string()),
    })
}

/// Step 5: the entry of each table, with its level, its data version and pin at `version`,
/// and its data token: the version at which this run wrote it, the previous token for one it
/// did not (MG-REQ-0251, MG-REQ-0258.2). The entry of a table of `copied` is kept as it is
/// (MG-REQ-1202.1).
pub(super) fn entries(
    location: &str,
    gold: &dyn StorageAdapter,
    tables: Vec<(Table, Option<VersionRef>)>,
    (levels, copied, reused): (&[TableLevel], &BTreeSet<String>, &BTreeSet<String>),
    version: &VersionRef,
    previous: Option<&Previous>,
    publication: &ManifestId,
) -> Result<Vec<Table>, PublishError> {
    tables
        .into_iter()
        .zip(levels)
        .map(|((mut table, written), level)| {
            if copied.contains(&table.name) {
                return Ok(table);
            }
            let kept = if reused.contains(&table.name) {
                table.data_token.clone()
            } else {
                previous
                    .and_then(|previous| previous.token(&table.name))
                    .map(str::to_owned)
            };
            let kept = kept.as_deref();
            let data = match (*level, written.as_ref(), kept) {
                (TableLevel::F, _, _) => TableData::Live,
                (TableLevel::C | TableLevel::CPlus, Some(_), _) => TableData::Written,
                (TableLevel::C | TableLevel::CPlus, None, Some(token)) => TableData::Kept(token),
                (_, Some(at), _) => TableData::ChangedAt(at.as_str()),
                (_, None, Some(token)) => TableData::ChangedAt(token),
                (_, None, None) => {
                    return Err(PublishError::NoToken {
                        table: table.name.clone(),
                    });
                }
            };
            table.data_token = data_token(*level, data, publication)?;
            table.data_version = versioned(*level).then(|| version.as_str().to_owned());
            table.pin = table_pin(location, gold, &table, *level, version)?;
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
    location: &str,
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
        .map_err(PublishError::gold(
            location,
            PublicationStep::Tokens,
            text!("publish-to-pin", table = &table.physical),
        ))?;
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
        contract_version: if documents.model_hash.is_some() {
            CONTRACT_VERSION
        } else {
            WITHOUT_METRICS
        },
        manifest_id: id.as_str().to_owned(),
        environment: stage.environment.to_owned(),
        previous_manifest_id: previous.map(|previous| previous.id.as_str().to_owned()),
        base_manifest_id: stage.base_manifest_id.map(str::to_owned),
        schema_document_id: documents.schema_document_id.clone(),
        state_document_id: documents.state_document_id.clone(),
        published_at: rfc3339(now),
        readable_until: rfc3339(readable_until(now, stage.rollback_window)),
        catalogs: ducklake_catalogs(&tables, &stage.data_paths)?,
        tables,
        model_hash: documents.model_hash.clone(),
        run_id: stage.run_id.to_owned(),
        mergus_version: stage.mergus_version.to_owned(),
        source_commit: stage.source_commit.map(str::to_owned),
        previous_hash: None,
        hash: String::new(),
    })
}
