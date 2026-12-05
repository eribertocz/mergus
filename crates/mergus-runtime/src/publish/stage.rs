//! Stage 6: the eight steps of a publication, in order, stopping at the first failure
//! (MG-REQ-0901); the pointer moves last, so a run publishes every table or none, and the
//! tables a failed run committed are restored before the next commit (MG-REQ-0902). Only
//! this stage writes gold (MG-REQ-0502).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use mergus_adapter::{AdapterError, BatchStream, StorageAdapter, VersionRef, WriteMode};
use mergus_catalog::{CatalogStore, DocumentId, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_plan::GateError;
use mergus_ports::{Clock, Random};
use mergus_quality::{BLOCKED, Gate};

use super::conform::conform;
use super::error::{PublicationStep, PublishError};
use super::evidence::{MissingVersion, check_external, withdraw};
use super::integrity::Integrity;
use super::lineage::qualities;
use super::manifest::{Previous, entries, previous};
use super::pending::{Restored, restore, settle};
use super::write::{Body, write_documents, write_manifest};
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

    /// Step 1, after the tests: the schema gate on the `catalog_schema` described from the
    /// candidates (MG-REQ-0720.2); every error that blocks, none when it passes.
    ///
    /// # Errors
    ///
    /// Fails when the gate cannot decide.
    fn check_schema(&mut self) -> Result<Vec<GateError>, StepFailure>;

    /// Step 3: runs Menura's integrity checks on the committed `version` and returns their
    /// results, as [`crate::run_checks`] does.
    ///
    /// # Errors
    ///
    /// Fails when the version cannot be published.
    fn check_integrity(&mut self, version: &VersionRef) -> Result<Integrity, StepFailure>;

    /// Step 4: builds and commits the summary tables of `version`.
    ///
    /// # Errors
    ///
    /// Fails when a summary cannot be built.
    fn build_summaries(&mut self, version: &VersionRef) -> Result<(), StepFailure>;

    /// Step 5: whether the version the A-ext `table` is pinned at, its `data_version`,
    /// still exists in its storage (MG-REQ-0912).
    ///
    /// # Errors
    ///
    /// Fails when the storage cannot be asked.
    fn version_exists(&mut self, table: &Table) -> Result<bool, StepFailure>;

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

/// The gold of a publication. Step 2 commits through its adapter, then releases it, so that
/// steps 3 and 4 can open the same storage; a later step that needs the adapter gets it again.
pub trait GoldStorage {
    /// The adapter, opened again when it was released.
    ///
    /// # Errors
    ///
    /// Fails when the storage cannot be opened.
    fn adapter(&mut self) -> Result<&mut dyn StorageAdapter, AdapterError>;

    /// Releases the adapter once step 2 has committed; nothing by default.
    fn release(&mut self) {}
}

/// An adapter that stays open for the whole publication.
impl<A: StorageAdapter> GoldStorage for A {
    fn adapter(&mut self) -> Result<&mut dyn StorageAdapter, AdapterError> {
        Ok(self)
    }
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
    /// `strict_integrity` of `project.toml`: whether a failed integrity check blocks the
    /// publication (MG-REQ-0805).
    pub strict_integrity: bool,
    /// The direct upstream models of each model of the plan, of any layer, through which a
    /// warning propagates (MG-REQ-0819.1).
    pub lineage: &'a BTreeMap<String, Vec<String>>,
}

/// A publication that moved the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    /// The manifest the pointer now names.
    pub manifest_id: ManifestId,
    /// The data version committed in step 2.
    pub version: VersionRef,
    /// The A-ext tables whose pinned version no longer exists, whose evidence was withdrawn
    /// (MG-REQ-0912): each a `diagnostic` event of severity `warning`.
    pub warnings: Vec<MissingVersion>,
}

/// Runs stage 6: publishes `tables` to `gold` and the catalog of `stage` in the eight steps
/// of MG-REQ-0901, stopping at the first failure. Every table this run computed is written
/// before the one commit of step 2, and the pointer moves last, so a failure publishes
/// nothing; data committed without a manifest is left for `expire` (MG-REQ-0902). Before
/// step 2, the run writes its pending record and restores the tables a failed run left in
/// one (MG-REQ-0902.2, MG-REQ-0902.3).
///
/// # Errors
///
/// Fails with [`PublishError::NoLevel`] before any step when a table has no level, and
/// otherwise with the error of the step that failed.
pub fn publish(
    stage: &Stage6<'_>,
    gold: &mut dyn GoldStorage,
    tables: Vec<GoldTable>,
    checks: &mut dyn PublicationChecks,
) -> Result<Published, PublishError> {
    let levels = levels(stage, &tables)?;
    let expected: Vec<String> = tables.iter().map(|t| t.entry.name.clone()).collect();
    let models: Vec<String> = tables.iter().map(|t| t.model.clone()).collect();
    let mut tables = tables;
    step1(stage, checks, &mut tables)?;
    let previous = previous(stage.catalog, stage.environment)?;
    let (restored, version, written) = step2(stage, gold, tables, previous.as_ref())?;
    verify(stage, checks, &version)?;
    let manifest_id = ManifestId::draw(stage.random);
    let recomputed: Vec<bool> = written.iter().map(|(_, written)| *written).collect();
    let mut tables = entries(
        gold.adapter().map_err(failed(PublicationStep::Tokens))?,
        written,
        &levels,
        &version,
        previous.as_ref(),
        &manifest_id,
    )?;
    qualities(
        stage.lineage,
        &models,
        &recomputed,
        previous.as_ref(),
        &mut tables,
    );
    let (documents, warnings) = evidence(stage, checks, &version, &tables)?;
    let body = Body {
        manifest_id: &manifest_id,
        previous: previous.as_ref(),
        documents: &documents,
        tables,
        expected: &expected,
        version: &version,
    };
    write_manifest(stage, body)?;
    settle(stage, &restored);
    Ok(Published {
        manifest_id,
        version,
        warnings,
    })
}

/// Step 1: the tests, then the schema gate, blocking before any commit (MG-REQ-0720.2).
fn step1(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    tables: &mut [GoldTable],
) -> Result<(), PublishError> {
    let gate = checks.run_tests().map_err(check(PublicationStep::Tests))?;
    gated(stage, &gate, tables)?;
    let blocked = checks
        .check_schema()
        .map_err(check(PublicationStep::Tests))?;
    if blocked.is_empty() {
        Ok(())
    } else {
        Err(PublishError::SchemaGate(blocked))
    }
}

/// Steps 3 and 4: the integrity checks of `version`, which block under `strict_integrity`
/// when one returned rows (MG-REQ-0805.1), then the summaries.
fn verify(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
) -> Result<(), PublishError> {
    let integrity = checks
        .check_integrity(version)
        .map_err(check(PublicationStep::Integrity))?;
    if stage.strict_integrity
        && let Some(failure) = integrity.strict_failure()
    {
        return Err(PublishError::Check {
            step: PublicationStep::Integrity,
            failure,
        });
    }
    checks
        .build_summaries(version)
        .map_err(check(PublicationStep::Summaries))
}

/// Steps 5 and 6: checks the versions of the A-ext tables (MG-REQ-0912), then builds the
/// catalog documents, checks them, withdraws the evidence Mergus cannot vouch for
/// (MG-REQ-0903) and stores them.
fn evidence(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    tables: &[Table],
) -> Result<(Documents, Vec<MissingVersion>), PublishError> {
    let warnings = check_external(checks, tables)?;
    let mut documents = checks
        .documents(version, tables)
        .map_err(check(PublicationStep::Documents))?;
    conform(stage.catalog, &documents)?;
    let withdrawn: BTreeSet<&str> = warnings.iter().map(|w| w.table.as_str()).collect();
    if let Some(state) = withdraw(&documents.state, tables, &withdrawn)? {
        documents.state = state;
        conform(stage.catalog, &documents)?;
    }
    write_documents(stage.catalog, &documents)?;
    Ok((documents, warnings))
}

/// Step 1, decided: a failing blocking test stops the run with [`BLOCKED`] and the manifest
/// that stays visible (MG-REQ-0803, MG-REQ-0816); otherwise each tested table carries the
/// counts of its tests, whose status [`qualities`] sets.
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
            table.entry.quality.passed = i64::from(tally.passed);
            table.entry.quality.warned = i64::from(tally.warned);
            table.entry.quality.failed = i64::from(tally.failed);
        }
    }
    Ok(())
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

/// Each table's entry after step 2, and whether the run wrote it.
type Written = Vec<(Table, bool)>;

/// Restores the tables a failed run left, then step 2, then releases the adapter of `gold`,
/// whether the commit succeeded or not.
fn step2(
    stage: &Stage6<'_>,
    gold: &mut dyn GoldStorage,
    tables: Vec<GoldTable>,
    previous: Option<&Previous>,
) -> Result<(Restored, VersionRef, Written), PublishError> {
    let adapter = gold.adapter().map_err(failed(PublicationStep::Commit))?;
    let restored = restore(stage, adapter, &tables, previous)?;
    let committed = commit(adapter, tables, &restored, previous);
    gold.release();
    let (version, written) = committed?;
    Ok((restored, version, written))
}

/// The failure of the gold storage at `step`.
fn failed(step: PublicationStep) -> impl Fn(mergus_adapter::AdapterError) -> PublishError {
    move |error| PublishError::Gold {
        step,
        message: error.to_string(),
    }
}

/// Step 2: writes every candidate, then commits them all at once with the `restored`
/// tables, which count as written. A table `previous` does not name is written with
/// `replace`, so rows a failed run left in it never reach readers (MG-REQ-0902.3).
fn commit(
    gold: &mut dyn StorageAdapter,
    tables: Vec<GoldTable>,
    restored: &Restored,
    previous: Option<&Previous>,
) -> Result<(VersionRef, Vec<(Table, bool)>), PublishError> {
    let failed = |error: mergus_adapter::AdapterError| PublishError::Gold {
        step: PublicationStep::Commit,
        message: error.to_string(),
    };
    let mut entries = Vec::with_capacity(tables.len());
    for table in tables {
        let physical = &table.entry.physical;
        let written = table.write.is_some() || restored.tables.contains(physical);
        if let Some((mode, data)) = table.write {
            let named = previous.is_some_and(|previous| previous.names(physical));
            let mode = if named { mode } else { WriteMode::Replace };
            gold.write(&table.entry.physical, mode, data)
                .map_err(failed)?;
        }
        entries.push((table.entry, written));
    }
    let version = gold.commit().map_err(failed)?;
    Ok((version, entries))
}

fn check(step: PublicationStep) -> impl Fn(StepFailure) -> PublishError {
    move |failure| PublishError::Check { step, failure }
}
