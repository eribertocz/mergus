//! A publication between its commit and its pointer (MG-REQ-0906.4): the row that its commit leaves in
//! `mergus.publication` says all that is written after it, so that the next command which writes
//! the environment ends it when the process that began it stopped there.

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::{Left, Publication};
use mergus_catalog::{CatalogError, CatalogStore, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::{Text, text};
use mergus_plan::StepFailure;
use mergus_ports::Clock;
use mergus_security::Witness;
use serde_json::{Value, json};

use super::error::{PublicationStep, PublishError};
use super::manifest::read_manifest;
use super::stage::{Documents, Stage6};
use super::store::PublicationStore;
use super::summary::Written;
use super::write::{check_secrets, write_documents, write_manifest};

/// The code of a table copied from `prod` that `prod` wrote since the run planned
/// (MG-REQ-1209.1).
pub const PROD_MOVED: &str = "MG-1207";

/// The step of the commit.
const STEP: PublicationStep = PublicationStep::Commit;

/// What ending a publication needs besides the store that holds it.
#[derive(Clone, Copy)]
pub struct Ending<'a> {
    /// The catalog its documents are written in.
    pub catalog: &'a CatalogStore<'a>,
    /// The environment whose pointer moves.
    pub environment: &'a str,
    /// The store, which a failure of its storage names (MG-REQ-0905.1).
    pub location: &'a str,
    /// The clock of the pointer's `moved_at`.
    pub clock: &'a dyn Clock,
    /// The publisher lease that the command holds; `None` when it takes none.
    pub lease: Option<&'a dyn crate::PointerLease>,
}

impl<'a> Ending<'a> {
    /// That of the publication of `stage`.
    pub(super) fn of(stage: &Stage6<'a>) -> Self {
        Self {
            catalog: stage.catalog,
            environment: stage.environment,
            location: stage.location,
            clock: stage.clock,
            lease: stage.lease,
        }
    }
}

/// One table copied from the `prod` manifest of the same store.
struct Reused {
    name: String,
    physical: String,
    token: String,
}

/// What is written after the commit of a publication.
pub(super) struct Record {
    /// The manifest, before it is sealed.
    manifest: MergusManifest,
    /// The new `catalog_schema`, when there is one.
    schema: Option<String>,
    /// The `catalog_state`.
    state: String,
    /// The tables whose data must still be that of the manifest they were copied from
    /// (MG-REQ-1209.1).
    reused: Vec<Reused>,
}

impl Record {
    /// What the publication of `stage`, of the tables `written`, writes after its commit.
    pub(super) fn new(
        stage: &Stage6<'_>,
        (manifest, documents): (MergusManifest, Documents),
        written: &Written,
    ) -> Self {
        let reused = written
            .iter()
            .map(|(table, _)| table)
            .filter(|table| stage.reused.contains(&table.name));
        let reused = reused.filter_map(|table| {
            Some(Reused {
                name: table.name.clone(),
                physical: table.physical.clone(),
                token: table.data_token.clone()?,
            })
        });
        let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
        Self {
            manifest,
            schema: documents.schema.map(text),
            state: text(documents.state),
            reused: reused.collect(),
        }
    }

    /// Its row in the store, for the manifest `manifest_id` of `environment`; `after` is the one
    /// that the commit must find.
    pub(super) fn publication(
        &self,
        environment: &str,
        manifest_id: &ManifestId,
        after: Option<String>,
    ) -> Publication {
        Publication {
            environment: environment.to_owned(),
            manifest_id: manifest_id.as_str().to_owned(),
            document: self.text(),
            after,
        }
    }

    /// It, as the store keeps it.
    fn text(&self) -> String {
        let reused = self.reused.iter().map(
            |table| json!({ "name": table.name, "physical": table.physical, "token": table.token }),
        );
        json!({
            "manifest": self.manifest,
            "schema": self.schema,
            "state": self.state,
            "reused": reused.collect::<Vec<_>>(),
        })
        .to_string()
    }

    /// The record that `left` holds, whose version is the one it committed.
    fn read(left: &Left) -> Option<Self> {
        let value: Value = serde_json::from_str(&left.version.put_in(&left.document)).ok()?;
        let text = |value: &Value, member: &str| value.get(member)?.as_str().map(str::to_owned);
        let reused = value.get("reused")?.as_array()?.iter();
        let reused = reused.map(|table| {
            Some(Reused {
                name: text(table, "name")?,
                physical: text(table, "physical")?,
                token: text(table, "token")?,
            })
        });
        Some(Self {
            manifest: serde_json::from_value(value.get("manifest")?.clone()).ok()?,
            schema: text(&value, "schema"),
            state: text(&value, "state")?,
            reused: reused.collect::<Option<_>>()?,
        })
    }

    /// INV-06 (MG-REQ-0145): none of what it writes holds a secret value that `witness` saw.
    pub(super) fn check_secrets(&self, witness: Option<&Witness>) -> Result<(), PublishError> {
        let document = |name| text!("publish-the-document", document = name);
        if let Some(schema) = &self.schema {
            check_secrets(witness, document("catalog_schema"), schema.as_bytes())?;
        }
        check_secrets(witness, document("catalog_state"), self.state.as_bytes())?;
        let whole = self.text();
        check_secrets(witness, text!("publish-the-manifest"), whole.as_bytes())
    }
}

/// The manifest of the last publication of the environment of `stage` that `gold` holds, `None`
/// before the first: the one this publication comes after.
///
/// # Errors
///
/// Fails with `MG-0201` when the pointer moved since the run read it, or that publication has not
/// ended: another command publishes the environment.
pub(super) fn committed_last(
    stage: &Stage6<'_>,
    gold: &dyn PublicationStore,
) -> Result<Option<String>, PublishError> {
    let ending = Ending::of(stage);
    let named = stage.catalog.latest(stage.environment);
    let named = named.map_err(PublishError::catalog(STEP))?;
    let left = read_left(&ending, gold)?;
    let begun = stage.previous.map(super::manifest::Previous::id);
    let under_way = |left: &Left| unfinished(&ending, left, named.as_ref());
    if named.as_ref() != begun || left.as_ref().map_or(Ok(false), under_way)? {
        return Err(overtaken(stage.environment));
    }
    Ok(left.map(|left| left.manifest_id))
}

/// The failure of a publication that another one of `environment` came before.
pub(super) fn overtaken(environment: &str) -> PublishError {
    PublishError::catalog(STEP)(CatalogError::Conflict {
        environment: environment.to_owned(),
    })
}

/// Ends the last publication that `gold` holds when the command that committed it stopped before
/// its pointer moved (MG-REQ-0906.4), and returns its manifest; `None` when there is none to end.
/// A command that writes the environment calls it before anything else.
///
/// # Errors
///
/// Fails when the store or the catalog cannot be read or written, and with `MG-1207` when `prod`
/// wrote a table that the publication reuses: it is then taken out of the store.
pub fn finish_left(
    ending: &Ending<'_>,
    gold: &mut dyn PublicationStore,
) -> Result<Option<ManifestId>, PublishError> {
    let Some(left) = read_left(ending, gold)? else {
        return Ok(None);
    };
    let named = ending.catalog.latest(ending.environment);
    let named = named.map_err(PublishError::catalog(STEP))?;
    if !unfinished(ending, &left, named.as_ref())? {
        return Ok(None);
    }
    complete(ending, gold, &left).map(Some)
}

/// The last publication of the environment that `gold` holds.
fn read_left(
    ending: &Ending<'_>,
    gold: &dyn PublicationStore,
) -> Result<Option<Left>, PublishError> {
    gold.left(ending.environment).map_err(PublishError::gold(
        ending.location,
        STEP,
        text!("publish-to-be-read"),
    ))
}

/// Whether the pointer, which names `named`, is still to move to the manifest of `left`: it names
/// the one before it, and no rollback withdrew it since.
fn unfinished(
    ending: &Ending<'_>,
    left: &Left,
    named: Option<&ManifestId>,
) -> Result<bool, PublishError> {
    let (id, record) = readable(left)?;
    let named = named.map(ManifestId::as_str);
    if named == Some(id.as_str()) || named != record.manifest.previous_manifest_id.as_deref() {
        return Ok(false);
    }
    let withdrawn = ending.catalog.withdrawal(ending.environment, &id);
    Ok(withdrawn.map_err(PublishError::catalog(STEP))?.is_none())
}

/// The identifier and the record of `left`.
fn readable(left: &Left) -> Result<(ManifestId, Record), PublishError> {
    let id = ManifestId::parse(&left.manifest_id);
    id.zip(Record::read(left)).ok_or_else(|| {
        let message = text!("publish-record-unreadable", manifest = &left.manifest_id);
        PublishError::Check {
            step: STEP,
            failure: StepFailure {
                rule: None,
                name: "mergus.publication".to_owned(),
                code: Some("MG-1304"),
                message,
            },
        }
    })
}

/// Steps 6 to 8 of the publication `left`, whose data is committed: the catalog documents, the
/// manifest and the pointer.
///
/// # Errors
///
/// Fails with `MG-1207` naming the first table that `prod` wrote since the run planned: it is taken
/// out of the store, and nothing reaches readers.
pub(super) fn complete(
    ending: &Ending<'_>,
    gold: &mut dyn PublicationStore,
    left: &Left,
) -> Result<ManifestId, PublishError> {
    let (id, record) = readable(left)?;
    if let Some(moved) = moved(ending, gold, &record, &left.version)? {
        forget(ending, gold, &id)?;
        return Err(moved);
    }
    let manifest = record.manifest;
    let documents = Documents {
        schema_document_id: manifest.schema_document_id.clone(),
        schema: record.schema.map(String::into_bytes),
        state_document_id: manifest.state_document_id.clone(),
        state: record.state.into_bytes(),
        model_hash: manifest.model_hash.clone(),
    };
    if let Err(error) = write_documents(ending.catalog, &documents) {
        // Its version has the documents of another store, so it can never end: the next
        // publication has a version of its own.
        if let PublishError::Catalog {
            source: CatalogError::AlreadyExists { .. },
            ..
        } = &error
        {
            forget(ending, gold, &id)?;
        }
        return Err(error);
    }
    let previous = manifest.previous_manifest_id.as_deref();
    let hash = previous
        .and_then(ManifestId::parse)
        .map(|previous| {
            let step = PublicationStep::Manifest;
            let bytes = ending.catalog.read_manifest(&previous);
            let bytes = bytes.map_err(PublishError::catalog(step))?;
            let read = read_manifest(&previous, &bytes).map_err(PublishError::chain(step))?;
            Ok::<_, PublishError>(read.hash)
        })
        .transpose()?;
    write_manifest(ending, &documents, manifest, hash.as_deref())?;
    Ok(id)
}

/// Takes the publication `id`, which cannot end, out of the store.
fn forget(
    ending: &Ending<'_>,
    gold: &mut dyn PublicationStore,
    id: &ManifestId,
) -> Result<(), PublishError> {
    let committing = text!("publish-to-commit");
    gold.withdraw(ending.environment, id.as_str())
        .map_err(PublishError::gold(ending.location, STEP, committing))
}

/// The failure of the first table of `record` copied from the `prod` manifest of the same store
/// whose data is, at the committed `version`, not that of its `data_token` (MG-REQ-1209.1): one
/// snapshot holds every entry.
fn moved(
    ending: &Ending<'_>,
    gold: &dyn PublicationStore,
    record: &Record,
    version: &VersionRef,
) -> Result<Option<PublishError>, PublishError> {
    for table in &record.reused {
        let since = VersionRef::new(table.token.as_str());
        let reading = || {
            text!(
                "publish-to-read-at",
                table = &table.physical,
                version = version.as_str()
            )
        };
        let unchanged = gold
            .unchanged_since(&table.physical, &since, version)
            .map_err(PublishError::gold(ending.location, STEP, reading()))?;
        if !unchanged {
            let (name, token) = (&table.name, &table.token);
            let message: Text = text!("publish-prod-wrote", table = name, token);
            return Ok(Some(PublishError::Check {
                step: STEP,
                failure: StepFailure {
                    rule: None,
                    name: name.clone(),
                    code: Some(PROD_MOVED),
                    message,
                },
            }));
        }
    }
    Ok(None)
}
