//! Stage 6: the eight steps of a publication, in order, stopping at the first failure
//! (MG-REQ-0901); the pointer moves last, so a run publishes every table or none
//! (MG-REQ-0902). Only this stage writes gold (MG-REQ-0502).

use std::collections::BTreeMap;
use std::time::Duration;

use mergus_adapter::{BatchStream, StorageAdapter, VersionRef, WriteMode};
use mergus_catalog::{
    CatalogError, CatalogStore, DocumentId, DocumentKind, ManifestId, Publication,
};
use mergus_contracts::generated::mergus_manifest_v1::{Quality, QualityStatus};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_ports::{Clock, Random};
use mergus_quality::{BLOCKED, Gate};

use super::conform::conform;
use super::error::{PublicationStep, PublishError};
use super::invariant::check_complete;
use super::manifest::{Previous, entries, manifest, previous};
use crate::StepFailure;

/// The steps of stage 6 that the caller gives: the tests of the candidates, Menura's
/// integrity checks and summaries, and the catalog documents of the publication.
pub trait PublicationChecks {
    /// Step 1: runs the tests of every candidate, before anything is written to gold
    /// (MG-REQ-0811), and returns their results, as [`crate::test_candidates`] does.
    ///
    /// # Errors
    ///
    /// Fails when the tests cannot run.
    fn run_tests(&mut self) -> Result<Gate, StepFailure>;

    /// Step 3: runs Menura's integrity checks on the committed `version`.
    ///
    /// # Errors
    ///
    /// Fails when the version cannot be published.
    fn check_integrity(&mut self, version: &VersionRef) -> Result<(), StepFailure>;

    /// Step 4: builds and commits the summary tables of `version`.
    ///
    /// # Errors
    ///
    /// Fails when a summary cannot be built.
    fn build_summaries(&mut self, version: &VersionRef) -> Result<(), StepFailure>;

    /// The catalog documents of `version`, whose table entries are `tables`, that step 6
    /// writes.
    ///
    /// # Errors
    ///
    /// Fails when a document cannot be built.
    fn documents(
        &mut self,
        version: &VersionRef,
        tables: &[Table],
    ) -> Result<Documents, StepFailure>;
}

/// The catalog documents of one publication, and the model hash its manifest copies.
#[derive(Clone, Debug, PartialEq)]
pub struct Documents {
    /// The identifier of the `catalog_schema` the manifest names.
    pub schema_document_id: DocumentId,
    /// The bytes of the new `catalog_schema`; `None` when the structure did not change and
    /// the document is already stored.
    pub schema: Option<Vec<u8>>,
    /// The identifier of the `catalog_state`.
    pub state_document_id: DocumentId,
    /// The bytes of the `catalog_state`.
    pub state: Vec<u8>,
    /// The `model_hash` of `integrity_checks` (MG-REQ-0214).
    pub model_hash: String,
}

/// One gold table of the plan.
pub struct GoldTable {
    /// The model that computes it, whose level stage 2 gave.
    pub model: String,
    /// Its manifest entry; stage 6 sets its `level`, `data_version`, `data_token` and `pin`.
    pub entry: Table,
    /// The candidate this run computed, and how it is written; `None` when this run did not
    /// compute the table.
    pub write: Option<(WriteMode, BatchStream)>,
}

/// What a publication needs besides its tables and the gold adapter.
pub struct Stage6<'a> {
    /// The catalog of the gold (MG-REQ-0245.1).
    pub catalog: &'a CatalogStore<'a>,
    /// The environment whose pointer moves.
    pub environment: &'a str,
    /// The level of each gold model, computed at stage 2 (MG-REQ-0911).
    pub levels: &'a BTreeMap<String, TableLevel>,
    /// The run.
    pub run_id: &'a str,
    /// The Mergus version, as in the plan.
    pub mergus_version: &'a str,
    /// The rollback window of the environment (MG-REQ-0904).
    pub rollback_window: Duration,
    /// The clock of `published_at`.
    pub clock: &'a dyn Clock,
    /// The source of the manifest identifier.
    pub random: &'a dyn Random,
}

/// A publication that moved the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    /// The manifest the pointer now names.
    pub manifest_id: ManifestId,
    /// The data version committed in step 2.
    pub version: VersionRef,
}

/// Runs stage 6: publishes `tables` to `gold` and the catalog of `stage` in the eight steps
/// of MG-REQ-0901, stopping at the first failure. Every table this run computed is written
/// before the one commit of step 2, and the pointer moves last, so a failure publishes
/// nothing; data committed without a manifest is left for `expire` (MG-REQ-0902).
///
/// # Errors
///
/// Fails with [`PublishError::NoLevel`] before any step when a table has no level, and
/// otherwise with the error of the step that failed.
pub fn publish(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    tables: Vec<GoldTable>,
    checks: &mut dyn PublicationChecks,
) -> Result<Published, PublishError> {
    let levels = levels(stage, &tables)?;
    let expected: Vec<String> = tables
        .iter()
        .map(|table| table.entry.name.clone())
        .collect();
    let mut tables = tables;
    let gate = checks.run_tests().map_err(check(PublicationStep::Tests))?;
    gated(stage, &gate, &mut tables)?;
    let (version, written) = commit(gold, tables)?;
    checks
        .check_integrity(&version)
        .map_err(check(PublicationStep::Integrity))?;
    checks
        .build_summaries(&version)
        .map_err(check(PublicationStep::Summaries))?;
    let previous = previous(stage.catalog, stage.environment)?;
    let manifest_id = ManifestId::draw(stage.random);
    let tables = entries(
        gold,
        written,
        &levels,
        &version,
        previous.as_ref(),
        &manifest_id,
    )?;
    let documents = checks
        .documents(&version, &tables)
        .map_err(check(PublicationStep::Documents))?;
    conform(stage.catalog, &documents)?;
    write_documents(stage.catalog, &documents)?;
    let body = Body {
        manifest_id: &manifest_id,
        previous: previous.as_ref(),
        documents: &documents,
        tables,
        expected: &expected,
        version: &version,
    };
    write_manifest(stage, body)?;
    Ok(Published {
        manifest_id,
        version,
    })
}

/// Step 1, decided: a failing blocking test stops the run with [`BLOCKED`] and the manifest
/// that stays visible (MG-REQ-0803, MG-REQ-0816); otherwise each tested table carries the
/// counts of its tests, `warned` when a `warn` test failed.
fn gated(stage: &Stage6<'_>, gate: &Gate, tables: &mut [GoldTable]) -> Result<(), PublishError> {
    if let Some(first) = gate.failures().next() {
        let visible =
            stage
                .catalog
                .latest(stage.environment)
                .map_err(|source| PublishError::Catalog {
                    step: PublicationStep::Tests,
                    source,
                })?;
        let message = gate
            .message(visible.as_ref().map(ManifestId::as_str))
            .unwrap_or_default();
        return Err(PublishError::Check {
            step: PublicationStep::Tests,
            failure: StepFailure {
                name: first.model.clone(),
                code: Some(BLOCKED),
                message,
            },
        });
    }
    for table in tables {
        if let Some(tally) = gate.tally(&table.model) {
            table.entry.quality = Quality {
                status: if tally.warned > 0 {
                    QualityStatus::Warned
                } else {
                    QualityStatus::Passed
                },
                passed: i64::from(tally.passed),
                warned: i64::from(tally.warned),
                failed: i64::from(tally.failed),
            };
        }
    }
    Ok(())
}

/// What the manifest of a publication is built from.
struct Body<'b> {
    manifest_id: &'b ManifestId,
    previous: Option<&'b Previous>,
    documents: &'b Documents,
    tables: Vec<Table>,
    /// The logical names of the tables of the plan, in order.
    expected: &'b [String],
    /// The version committed in step 2.
    version: &'b VersionRef,
}

/// Steps 7 and 8: checks that the manifest is complete (INV-01), seals it, writes it and
/// moves the pointer through the writer of `mergus-catalog`.
fn write_manifest(stage: &Stage6<'_>, body: Body<'_>) -> Result<(), PublishError> {
    let now = stage.clock.now();
    let Body {
        manifest_id,
        previous,
        documents,
        tables,
        expected,
        version,
    } = body;
    let manifest = manifest(stage, manifest_id, previous, documents, tables, now)?;
    check_complete(&manifest, expected, version)?;
    let sealed =
        mergus_catalog::seal(manifest, previous.map(Previous::hash)).map_err(|source| {
            PublishError::Chain {
                step: PublicationStep::Manifest,
                source,
            }
        })?;
    let publication = Publication {
        schema: documents.schema.as_deref(),
        state: &documents.state,
        manifest: &sealed,
        moved_at: now,
        clock: stage.clock,
    };
    stage
        .catalog
        .publish(&publication)
        .map_err(|source| PublishError::Catalog {
            step: written_at(&source),
            source,
        })
}

/// The level of each table, in the order of `tables`, before any step runs.
fn levels(stage: &Stage6<'_>, tables: &[GoldTable]) -> Result<Vec<TableLevel>, PublishError> {
    tables
        .iter()
        .map(|table| {
            stage
                .levels
                .get(&table.model)
                .copied()
                .ok_or_else(|| PublishError::NoLevel {
                    model: table.model.clone(),
                })
        })
        .collect()
}

/// Step 2: writes every candidate, then commits them all at once.
fn commit(
    gold: &mut dyn StorageAdapter,
    tables: Vec<GoldTable>,
) -> Result<(VersionRef, Vec<(Table, bool)>), PublishError> {
    let failed = |error: mergus_adapter::AdapterError| PublishError::Gold {
        step: PublicationStep::Commit,
        message: error.to_string(),
    };
    let mut entries = Vec::with_capacity(tables.len());
    for table in tables {
        let written = table.write.is_some();
        if let Some((mode, data)) = table.write {
            gold.write(&table.entry.physical, mode, data)
                .map_err(failed)?;
        }
        entries.push((table.entry, written));
    }
    let version = gold.commit().map_err(failed)?;
    Ok((version, entries))
}

/// Step 6: stores the new `catalog_schema`, then the `catalog_state`. A document already
/// stored with the same bytes is kept: a publication that wrote no table keeps the previous
/// snapshot.
fn write_documents(catalog: &CatalogStore<'_>, documents: &Documents) -> Result<(), PublishError> {
    let failed = |source| PublishError::Catalog {
        step: PublicationStep::Documents,
        source,
    };
    if let Some(schema) = &documents.schema {
        keep(
            catalog,
            DocumentKind::Schema,
            &documents.schema_document_id,
            schema,
        )
        .map_err(failed)?;
    }
    keep(
        catalog,
        DocumentKind::State,
        &documents.state_document_id,
        &documents.state,
    )
    .map_err(failed)
}

fn keep(
    catalog: &CatalogStore<'_>,
    kind: DocumentKind,
    id: &DocumentId,
    bytes: &[u8],
) -> Result<(), CatalogError> {
    match catalog.write_document(kind, id, bytes) {
        Err(error @ CatalogError::AlreadyExists { .. }) => {
            if catalog.read_document(kind, id)? == bytes {
                Ok(())
            } else {
                Err(error)
            }
        }
        written => written,
    }
}

/// The step of a failure of the writer, which checks the documents step 6 already wrote,
/// writes the manifest (step 7), then moves the pointer (step 8): a failure that is not the
/// pointer's is the manifest's.
fn written_at(error: &CatalogError) -> PublicationStep {
    match error {
        CatalogError::Conflict { .. } | CatalogError::MalformedPointer { .. } => {
            PublicationStep::Pointer
        }
        CatalogError::AlreadyExists { key }
        | CatalogError::NotFound { key }
        | CatalogError::Port { key, .. } => {
            if key.ends_with("latest") {
                PublicationStep::Pointer
            } else {
                PublicationStep::Manifest
            }
        }
    }
}

fn check(step: PublicationStep) -> impl Fn(StepFailure) -> PublishError {
    move |failure| PublishError::Check { step, failure }
}
