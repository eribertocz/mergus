//! Stage 6: the eight steps of a publication, in order, stopping at the first failure
//! (MG-REQ-0901); the pointer moves last, so a run publishes every table or none, and the
//! tables a failed run committed are restored before the next commit (MG-REQ-0902). Only
//! this stage writes gold (MG-REQ-0502).

use std::collections::BTreeMap;
use std::time::Duration;

use mergus_adapter::{BatchStream, StorageAdapter, VersionRef, WriteMode};
use mergus_catalog::{CatalogStore, DocumentId, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_ports::{CancelToken, Clock, Random};
use mergus_quality::{BLOCKED, Gate};

use super::conform::conform;
use super::error::{PublicationStep, PublishError};
use super::evidence::withdraw;
use super::integrity::{Integrity, OmittedCheck};
use super::lineage::qualities;
use super::manifest::{Previous, entries};
use super::pending::{Restored, restore, settle};
use super::storable::storable;
use super::write::{Body, write_documents, write_manifest};
use crate::StepFailure;

/// The steps of stage 6 that the caller gives: the tests of the candidates, Menura's
/// integrity checks and the catalog documents of the publication.
pub trait PublicationChecks {
    /// Step 1: runs the tests of every candidate, before anything is written to gold
    /// (MG-REQ-0811), and returns their results, as [`crate::test_candidates`] does.
    ///
    /// # Errors
    ///
    /// Fails when the tests cannot run.
    fn run_tests(&mut self) -> Result<Gate, StepFailure>;

    /// Step 3: runs Menura's integrity checks on the committed `version` and returns their
    /// results, as [`crate::run_checks`] does, with the `catalog_schema` they read and the
    /// model hash.
    ///
    /// # Errors
    ///
    /// Fails when the version cannot be published.
    fn check_integrity(&mut self, version: &VersionRef) -> Result<Verified, StepFailure>;

    /// The catalog documents of `version`, whose table entries are `tables`, that step 6
    /// writes, from what step 3 `verified`.
    ///
    /// # Errors
    ///
    /// Fails when a document cannot be built.
    fn documents(
        &mut self,
        version: &VersionRef,
        verified: &Verified,
        tables: &[Table],
    ) -> Result<Documents, StepFailure>;
}

/// What step 3 gives the documents of step 6.
#[derive(Clone, Debug, PartialEq)]
pub struct Verified {
    /// The results of the integrity checks.
    pub integrity: Integrity,
    /// The identifier of the `catalog_schema` the checks read.
    pub schema_document_id: DocumentId,
    /// The bytes of the new `catalog_schema`; `None` when the structure did not change and
    /// the document is already stored.
    pub schema: Option<Vec<u8>>,
    /// The `model_hash` of `integrity_checks` (MG-REQ-0214).
    pub model_hash: String,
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
    /// `strict_integrity` of `project.toml`: whether a failed integrity check blocks the
    /// publication (MG-REQ-0805).
    pub strict_integrity: bool,
    /// The direct upstream models of each model of the plan, of any layer, through which a
    /// warning propagates (MG-REQ-0819.1).
    pub lineage: &'a BTreeMap<String, Vec<String>>,
    /// The gold location, which a failure of its storage names (MG-REQ-0905.1).
    pub location: &'a str,
    /// The manifest the pointer named, read once before step 1 (MG-REQ-0905.5).
    pub previous: Option<&'a Previous>,
    /// The run's cancel token, checked before each step (MG-REQ-0905.4).
    pub cancel: &'a CancelToken,
}

/// A publication that moved the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    /// The manifest the pointer now names.
    pub manifest_id: ManifestId,
    /// The data version committed in step 2.
    pub version: VersionRef,
    /// The integrity checks that could not run (MG-REQ-0235): each an `MG-0210` warning.
    pub omitted: Vec<OmittedCheck>,
}

/// Runs stage 6: publishes `tables` to `gold` and the catalog of `stage` in the eight steps
/// of MG-REQ-0901, stopping at the first failure. Every table this run computed is written
/// before the one commit of step 2, and the pointer moves last, so a failure publishes
/// nothing; data committed without a manifest is left for `expire` (MG-REQ-0902). Before
/// step 1, every candidate column must have a type gold stores exactly (MG-REQ-0905.3).
/// Before step 2, the run writes its pending record and restores the tables a failed run
/// left in one (MG-REQ-0902.2, MG-REQ-0902.3). The run's cancel token is checked before each
/// step, and a step that fails once it is set ends the publication as cancelled
/// (MG-REQ-0905.4).
///
/// Returns `None` when the publication was cancelled: the pointer did not move.
///
/// # Errors
///
/// Fails with [`PublishError::NoLevel`] or [`PublishError::UnstorableType`] before any step,
/// and otherwise with the error of the step that failed.
pub fn publish(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    tables: Vec<GoldTable>,
    checks: &mut dyn PublicationChecks,
) -> Result<Option<Published>, PublishError> {
    match steps(stage, gold, tables, checks) {
        Ok(published) => Ok(Some(published)),
        Err(Stop::Cancelled) => Ok(None),
        Err(Stop::Failed(_)) if stage.cancel.is_cancelled() => Ok(None),
        Err(Stop::Failed(error)) => Err(error),
    }
}

/// Why the steps stopped.
enum Stop {
    /// The run's cancel token was set before a step.
    Cancelled,
    /// A step failed.
    Failed(PublishError),
}

impl From<PublishError> for Stop {
    fn from(error: PublishError) -> Self {
        Self::Failed(error)
    }
}

/// Stops when the run's cancel token is set.
fn proceed(stage: &Stage6<'_>) -> Result<(), Stop> {
    if stage.cancel.is_cancelled() {
        Err(Stop::Cancelled)
    } else {
        Ok(())
    }
}

/// The steps of [`publish`], in order.
fn steps(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    mut tables: Vec<GoldTable>,
    checks: &mut dyn PublicationChecks,
) -> Result<Published, Stop> {
    let levels = levels(stage, &tables)?;
    storable(gold, &tables)?;
    let expected: Vec<String> = tables.iter().map(|t| t.entry.name.clone()).collect();
    let models: Vec<String> = tables.iter().map(|t| t.model.clone()).collect();
    proceed(stage)?;
    let gate = checks
        .run_tests()
        .map_err(PublishError::check(PublicationStep::Tests))?;
    gated(stage, &gate, &mut tables)?;
    proceed(stage)?;
    let restored = restore(stage, gold, &tables, stage.previous)?;
    let (version, written) = commit(stage, gold, tables, &restored)?;
    proceed(stage)?;
    let verified = verify(stage, checks, &version)?;
    proceed(stage)?;
    let (manifest_id, tables) = step5(stage, gold, written, &levels, &models, &version)?;
    proceed(stage)?;
    let documents = evidence(stage, checks, &version, &verified, &tables)?;
    proceed(stage)?;
    let body = Body {
        manifest_id: &manifest_id,
        previous: stage.previous,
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
        omitted: verified.integrity.omitted,
    })
}

/// Step 5: the identifier of the new manifest, and the entry of each table at `version`,
/// with its token, pin and quality.
fn step5(
    stage: &Stage6<'_>,
    gold: &dyn StorageAdapter,
    written: Written,
    levels: &[TableLevel],
    models: &[String],
    version: &VersionRef,
) -> Result<(ManifestId, Vec<Table>), PublishError> {
    let manifest_id = ManifestId::draw(stage.random);
    let previous = stage.previous;
    let recomputed: Vec<bool> = written.iter().map(|(_, written)| *written).collect();
    let mut tables = entries(
        stage.location,
        gold,
        written,
        levels,
        version,
        previous,
        &manifest_id,
    )?;
    qualities(stage.lineage, models, &recomputed, previous, &mut tables);
    Ok((manifest_id, tables))
}

/// Step 3: the integrity checks of `version`, which block under `strict_integrity` when one
/// returned rows (MG-REQ-0805.1). Step 4 builds no summary table in this phase.
fn verify(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
) -> Result<Verified, PublishError> {
    let verified = checks
        .check_integrity(version)
        .map_err(PublishError::check(PublicationStep::Integrity))?;
    if stage.strict_integrity
        && let Some(failure) = verified.integrity.strict_failure()
    {
        return Err(PublishError::Check {
            step: PublicationStep::Integrity,
            failure,
        });
    }
    Ok(verified)
}

/// Step 6: builds the catalog documents, checks them, withdraws the evidence Mergus cannot
/// vouch for (MG-REQ-0903) and stores them.
fn evidence(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    verified: &Verified,
    tables: &[Table],
) -> Result<Documents, PublishError> {
    let mut documents = checks
        .documents(version, verified, tables)
        .map_err(PublishError::check(PublicationStep::Documents))?;
    conform(stage.catalog, &documents)?;
    if let Some(state) = withdraw(&documents.state, tables)? {
        documents.state = state;
        conform(stage.catalog, &documents)?;
    }
    write_documents(stage.catalog, &documents)?;
    Ok(documents)
}

/// Step 1, decided: a failing blocking test stops the run with [`BLOCKED`] and the manifest
/// that stays visible (MG-REQ-0803, MG-REQ-0816); otherwise each tested table carries the
/// counts of its tests, whose status [`qualities`] sets.
fn gated(stage: &Stage6<'_>, gate: &Gate, tables: &mut [GoldTable]) -> Result<(), PublishError> {
    if let Some(first) = gate.failures().next() {
        let visible = stage.previous.map(|previous| previous.id().as_str());
        let message = gate.message(visible).unwrap_or_default();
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

/// Step 2: writes every candidate, then commits them all at once with the `restored`
/// tables, which count as written. A table the previous manifest does not name is written
/// with `replace`, so rows a failed run left in it never reach readers (MG-REQ-0902.3).
fn commit(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    tables: Vec<GoldTable>,
    restored: &Restored,
) -> Result<(VersionRef, Written), PublishError> {
    let step = PublicationStep::Commit;
    let mut entries = Vec::with_capacity(tables.len());
    for table in tables {
        let physical = &table.entry.physical;
        let written = table.write.is_some() || restored.tables.contains(physical);
        if let Some((mode, data)) = table.write {
            let named = stage
                .previous
                .is_some_and(|previous| previous.names(physical));
            let mode = if named { mode } else { WriteMode::Replace };
            let writing = format!("write `{physical}`");
            gold.write(physical, mode, data)
                .map_err(PublishError::gold(stage.location, step, &writing))?;
        }
        entries.push((table.entry, written));
    }
    let version = gold
        .commit()
        .map_err(PublishError::gold(stage.location, step, "commit"))?;
    Ok((version, entries))
}
