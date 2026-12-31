//! Stage 6: the steps of a publication, in order, stopping at the first failure (MG-REQ-0901):
//! everything that can fail is done on the candidates, then one transaction writes every result
//! (MG-REQ-0906), and the pointer moves last. Only this stage writes gold (MG-REQ-0502).

use mergus_contracts::text;
use mergus_security::Witness;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use arrow::datatypes::SchemaRef;
use mergus_adapter::{BatchStream, VersionRef, WriteMode};
use mergus_adapter_ducklake::StoredRow;
use mergus_catalog::{CatalogStore, DocumentId, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::{OlderInput, Table, TableLevel};
use mergus_menura::Check;
use mergus_plan::{GateError, StepFailure};
use mergus_ports::{CancelToken, Clock, Random};
use mergus_quality::Gate;

use super::error::{PublicationStep, PublishError};
use super::integrity::{Integrity, OmitCause, OmittedCheck};
use super::manifest::Previous;
use super::record::committed_last;
use super::step1::step1;
use super::steps::{finish, levels, verify, write};
use super::storable::storable;
use super::store::PublicationStore;
use super::summary::{Entries, Summaries, SummaryPlan, SummaryRows, step4};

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

    /// Step 1, after the tests: every error of the schema gate on the candidates
    /// (MG-REQ-0720.2).
    ///
    /// # Errors
    ///
    /// Fails when the gate cannot decide.
    fn check_schema(&mut self) -> Result<Vec<GateError>, StepFailure>;

    /// Step 4, first: the `catalog_schema` of `version`, which the publication is about to commit,
    /// and the checks Menura generates from it, none of which ran yet.
    ///
    /// # Errors
    ///
    /// Fails when the version cannot be published.
    fn describe(&mut self, version: &VersionRef) -> Result<Verified, StepFailure>;

    /// Step 3: runs Menura's integrity checks, those of `verified`, on `version`, and returns
    /// their results, as [`crate::run_checks`] does.
    ///
    /// # Errors
    ///
    /// Fails when the run is cancelled, or a result cannot be recorded.
    fn check_integrity(
        &mut self,
        version: &VersionRef,
        verified: &Verified,
    ) -> Result<Integrity, StepFailure>;

    /// Step 4: the summaries to build on `version`, from the checks of kind `summary` of
    /// `verified`, given the logical names of the tables that this publication `written`
    /// (MG-REQ-0237.4). The default builds none.
    ///
    /// # Errors
    ///
    /// Fails when a summary check lacks `coverage_grain` or `base` (MG-REQ-0237.2), or its
    /// base has no `partitions` or a grain that does not group exactly (MG-REQ-0237.5).
    fn plan_summaries(
        &mut self,
        version: &VersionRef,
        verified: &Verified,
        written: &BTreeSet<String>,
    ) -> Result<Vec<SummaryPlan>, StepFailure> {
        let _ = (version, verified, written);
        Ok(Vec::new())
    }

    /// Step 4: runs the build of `plan` on `version` (MG-REQ-0237.6). `Err` inside `Ok` when
    /// it does not run to completion (MG-REQ-0237.9).
    ///
    /// # Errors
    ///
    /// Fails when the build cannot be run at all, or the run is cancelled.
    fn build_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<SummaryRows, OmitCause>, StepFailure> {
        let _ = version;
        Err(no_summaries(plan))
    }

    /// Step 4: runs the check of `plan` on `version`, which holds its summary, with the same
    /// bindings as its build (MG-REQ-0237.6), and returns the number of rows it returned.
    /// `Err` inside `Ok` when it does not run to completion (MG-REQ-0237.9).
    ///
    /// # Errors
    ///
    /// Fails when the check cannot be run at all, or the run is cancelled.
    fn check_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<i64, OmitCause>, StepFailure> {
        let _ = version;
        Err(no_summaries(plan))
    }

    /// The catalog documents of `version`, whose table entries are `tables`, that step 6
    /// writes, from what steps 4 and 3 `verified`.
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

/// What steps 4 and 3 give the documents of step 6.
#[derive(Clone, Debug, PartialEq)]
pub struct Verified {
    /// The results of the integrity checks.
    pub integrity: Integrity,
    /// The identifier of the `catalog_schema` the checks read.
    pub schema_document_id: DocumentId,
    /// The bytes of the new `catalog_schema`; `None` when the structure did not change and
    /// the document is already stored.
    pub schema: Option<Vec<u8>>,
    /// The `model_hash` of `integrity_checks` (MG-REQ-0214); `None` for a project with no
    /// semantic model, which has no check (MG-REQ-0751).
    pub model_hash: Option<String>,
    /// The checks of `integrity_checks`, those of kind `summary` included, which step 4 builds
    /// from.
    pub checks: Vec<Check>,
    /// What step 4 did; empty until it ran.
    pub summaries: Summaries,
}

/// The failure of a caller that plans summaries it cannot build.
fn no_summaries(plan: &SummaryPlan) -> StepFailure {
    StepFailure {
        rule: None,
        name: plan.name.clone(),
        code: Some("MG-1304"),
        message: text!("publish-builds-no-summary"),
    }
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
    /// The `model_hash` of `integrity_checks` (MG-REQ-0214); `None` for a project with no
    /// semantic model, whose manifest is of version 2 (MG-REQ-0220).
    pub model_hash: Option<String>,
}

/// One gold table of the plan.
pub struct GoldTable<'a> {
    /// The model that computes it, whose level stage 2 gave.
    pub model: String,
    /// Its manifest entry; stage 6 sets its `level`, `data_version`, `data_token` and `pin`.
    pub entry: Table,
    /// The candidate this run computed, and how it is written; `None` when this run did not
    /// compute the table.
    pub write: Option<(WriteMode, Candidate<'a>)>,
}

/// What a publication writes.
pub struct Results<'a> {
    /// The gold tables of the plan.
    pub gold: Vec<GoldTable<'a>>,
    /// The intermediates of the plan that the store does not hold yet (MG-REQ-0531.1).
    pub intermediate: Vec<Intermediate<'a>>,
}

impl<'a> From<Vec<GoldTable<'a>>> for Results<'a> {
    fn from(gold: Vec<GoldTable<'a>>) -> Self {
        Self {
            gold,
            intermediate: Vec::new(),
        }
    }
}

/// One intermediate to store.
pub struct Intermediate<'a> {
    /// Its row of `mergus.stored`, which names its table.
    pub row: StoredRow,
    /// Its rows.
    pub rows: Candidate<'a>,
}

/// The rows of a result, opened only when they are written: a run has as many results as models,
/// and none is held in memory.
pub struct Candidate<'a> {
    /// Their schema.
    schema: SchemaRef,
    /// Opens them.
    open: Box<dyn FnOnce() -> Result<BatchStream, StepFailure> + 'a>,
}

impl<'a> Candidate<'a> {
    /// The rows of `schema` that `open` opens.
    pub fn new(
        schema: SchemaRef,
        open: impl FnOnce() -> Result<BatchStream, StepFailure> + 'a,
    ) -> Self {
        Self {
            schema,
            open: Box::new(open),
        }
    }

    /// Their schema.
    pub(super) fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    /// Opens them.
    pub(crate) fn open(self) -> Result<BatchStream, PublishError> {
        (self.open)().map_err(PublishError::check(PublicationStep::Commit))
    }
}

impl From<BatchStream> for Candidate<'_> {
    fn from(rows: BatchStream) -> Self {
        Self::new(rows.schema(), || Ok(rows))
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
    /// The store, which a failure of its storage names (MG-REQ-0905.1).
    pub location: &'a str,
    /// The manifest the pointer named, read once before step 1 (MG-REQ-0905.5).
    pub previous: Option<&'a Previous>,
    /// The run's cancel token, checked before each step (MG-REQ-0905.4).
    pub cancel: &'a CancelToken,
    /// The witness of the secret values the process read, which checks the catalog
    /// documents and the manifest before they are written (MG-REQ-0145); `None` checks
    /// nothing.
    pub witness: Option<&'a Witness>,
    /// The tables whose entry is copied unchanged from another environment's manifest,
    /// by name: step 5 keeps their version, token, pin and quality (MG-REQ-1202.1).
    pub copied: BTreeSet<String>,
    /// The data path of each DuckLake catalog the tables are stored in, by its manifest
    /// `location`: the `data_path` of its `catalogs[]` entry (MG-REQ-0254.8).
    pub data_paths: BTreeMap<String, String>,
    /// The tables whose entry is copied from the `prod` manifest of the same store, by
    /// name: step 5 pins them at the new snapshot and keeps the rest of their entry, once
    /// their `data_token` there is checked to be the copied one (MG-REQ-1209.1).
    pub reused: BTreeSet<String>,
    /// The `base_manifest_id` of the manifest: the `prod` manifest an environment other than
    /// `prod` read when it planned (MG-REQ-1209.2).
    pub base_manifest_id: Option<&'a str>,
    /// The `source_commit` of the manifest (MG-REQ-1209.3).
    pub source_commit: Option<&'a str>,
    /// Whether the store has the names this environment publishes (MG-REQ-0544.1): one that
    /// shares the store of `prod` leaves those of `prod`.
    pub names: bool,
    /// The publisher lease the run holds, renewed once more immediately before the pointer
    /// moves (MG-REQ-0734.3); `None` when the run takes none.
    pub lease: Option<&'a dyn crate::PointerLease>,
    /// Whether it replaces the stored intermediates of another environment (MG-REQ-0526.4).
    pub replaces_others: bool,
    /// The reason of each table in breach at publication, by name: its `health.status` is
    /// `stale` (MG-REQ-0259.3, MG-REQ-0732.2).
    pub breaches: &'a BTreeMap<String, String>,
    /// The tables of raw whose rows are of an earlier load than the others that each table comes
    /// from, by name (MG-REQ-0755.3).
    pub older: &'a BTreeMap<String, Vec<OlderInput>>,
}

/// A publication that ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    /// The manifest the pointer names.
    pub manifest_id: ManifestId,
    /// The data version it committed; `None` when nothing changed, so that nothing was published
    /// and the pointer still names the manifest it named (MG-REQ-0757.4).
    pub version: Option<VersionRef>,
    /// The integrity checks, and the builds and checks of summaries, that could not run
    /// (MG-REQ-0235, MG-REQ-0237.9): each an `MG-0210` warning.
    pub omitted: Vec<OmittedCheck>,
}

/// Runs stage 6: publishes `results` to `gold` and the catalog of `stage` in the steps of
/// MG-REQ-0901, stopping at the first failure. Everything that can block runs on the candidates
/// before one transaction writes every table, the summaries, the rows of `mergus.stored` and what
/// the manifest will say (MG-REQ-0906); the manifest and the pointer come after it, and
/// [`finish_left`](crate::finish_left) writes them when the process died in between. Before step 1,
/// every candidate column must have a type that `gold` stores exactly (MG-REQ-0905.3). The run's
/// cancel token is checked before each step up to the commit, and a step that fails once it is set
/// ends the publication as cancelled (MG-REQ-0905.4).
///
/// Returns `None` when the publication was cancelled: the pointer did not move.
///
/// # Errors
///
/// Fails with [`PublishError::NoLevel`] or [`PublishError::UnstorableType`] before any step,
/// and otherwise with the error of the step that failed.
pub fn publish<'r>(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    results: impl Into<Results<'r>>,
    checks: &mut dyn PublicationChecks,
) -> Result<Option<Published>, PublishError> {
    match steps(stage, gold, results.into(), checks) {
        Ok(published) => Ok(Some(published)),
        Err(Stop::Cancelled) => Ok(None),
        Err(Stop::Failed(_)) if stage.cancel.is_cancelled() => Ok(None),
        Err(Stop::Failed(error)) => Err(error),
    }
}

/// Why the steps stopped.
pub(super) enum Stop {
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
pub(super) fn proceed(stage: &Stage6<'_>) -> Result<(), Stop> {
    if stage.cancel.is_cancelled() {
        Err(Stop::Cancelled)
    } else {
        Ok(())
    }
}

/// The steps of [`publish`], in order.
fn steps(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    results: Results<'_>,
    checks: &mut dyn PublicationChecks,
) -> Result<Published, Stop> {
    let mut tables = results.gold;
    let levels = levels(stage, &tables)?;
    storable(gold, &tables, &results.intermediate)?;
    let expected: Vec<String> = tables.iter().map(|t| t.entry.name.clone()).collect();
    let models: Vec<String> = tables.iter().map(|t| t.model.clone()).collect();
    proceed(stage)?;
    step1(stage, checks, &mut tables)?;
    proceed(stage)?;
    let after = committed_last(stage, gold)?;
    let (written, back) = write(stage, gold, tables)?;
    let mut entries = Entries {
        written,
        back,
        levels,
        models,
        expected,
    };
    let next = VersionRef::next();
    let mut verified = checks
        .describe(&next)
        .map_err(PublishError::check(PublicationStep::Integrity))?;
    proceed(stage)?;
    verified.summaries = step4(stage, gold, checks, &next, &verified, &mut entries)?;
    proceed(stage)?;
    verify(stage, checks, &next, &mut verified)?;
    proceed(stage)?;
    finish(
        stage,
        gold,
        checks,
        (&entries, verified),
        (results.intermediate, after),
    )
}
