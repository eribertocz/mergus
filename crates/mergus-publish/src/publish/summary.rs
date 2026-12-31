//! Step 4 of stage 6: the summary tables, built only from the checks of kind `summary` of
//! `integrity_checks` (MG-REQ-0237), written with `replace` and committed in one more
//! snapshot (MG-REQ-0258.2), then verified by their checks on that snapshot (MG-REQ-0237.6).

use mergus_contracts::text;
use std::collections::BTreeSet;

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::datatypes::SchemaRef;
use mergus_adapter::{BatchStream, StorageAdapter, VersionRef, WriteMode};
use mergus_catalog::PeriodVersion;
use mergus_contracts::generated::mergus_manifest_v1::{QualityStatus, Table, TableLevel};
use mergus_menura::{Check, SummaryRange};
use mergus_plan::StepFailure;

use super::error::{PublicationStep, PublishError};
use super::integrity::{CheckResult, CheckStatus, Integrity, OmitCause, OmittedCheck};
use super::pending::{Restored, extend_record};
use super::stage::{PublicationChecks, Stage6, Stop, Verified, proceed};

/// The code of a check of kind `summary` that lacks `coverage_grain` or `base`
/// (MG-REQ-0237.2): exit code 1.
pub const SUMMARY_MEMBER_MISSING: &str = "MG-0212";

/// The code of a summary whose base has no `partitions`, or whose coverage grain is not made
/// of whole periods of the base's grain (MG-REQ-0237.5): exit code 1.
pub const SUMMARY_GRAIN: &str = "MG-0213";

/// The step of the failures of this module.
const STEP: PublicationStep = PublicationStep::Summaries;

/// A summary that step 4 builds (MG-REQ-0237.4), as the caller planned it.
#[derive(Clone, Debug, PartialEq)]
pub struct SummaryPlan {
    /// Its check of kind `summary`.
    pub check: Check,
    /// Its logical name, which is also its physical table (MG-REQ-0237.7).
    pub name: String,
    /// The logical name of its base.
    pub base: String,
    /// The range it is built over; `None` when the base lists no period.
    pub range: Option<SummaryRange>,
    /// Every period of the base's `partitions` with its token, as the `catalog_state` being
    /// built lists them (MG-REQ-0237.8).
    pub built_from: Vec<PeriodVersion>,
}

/// The rows a summary's build returned, with exactly the columns of `build.columns`, in
/// that order (MG-REQ-0237.1).
#[derive(Clone, Debug)]
pub struct SummaryRows {
    /// Their schema.
    pub schema: SchemaRef,
    /// The rows.
    pub batches: Vec<RecordBatch>,
}

impl SummaryRows {
    fn count(&self) -> usize {
        self.batches.iter().map(RecordBatch::num_rows).sum()
    }

    fn stream(&self) -> BatchStream {
        let batches = self.batches.clone().into_iter().map(Ok);
        Box::new(RecordBatchIterator::new(batches, self.schema.clone()))
    }
}

/// A summary that step 4 built and committed.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltSummary {
    /// What was built.
    pub plan: SummaryPlan,
    /// How its check ended; `None` when it did not run to completion or did not run, as when
    /// the base lists no period.
    pub status: Option<CheckStatus>,
    /// The number of rows its check returned.
    pub failing_rows: i64,
}

/// What step 4 did, which step 6 writes into `catalog_state`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summaries {
    /// The summaries built, in order.
    pub built: Vec<BuiltSummary>,
    /// The summaries omitted from `catalog_state` (MG-REQ-0237.5, MG-REQ-0237.9), which
    /// count as withdrawn (MG-REQ-0237.10).
    pub withdrawn: BTreeSet<String>,
    /// The builds and checks that did not run to completion, each an `MG-0210` warning.
    pub omitted: Vec<OmittedCheck>,
}

/// Each table's entry, and the version at which this run wrote it; `None` when it did not.
pub(super) type Written = Vec<(Table, Option<VersionRef>)>;

/// The tables of the manifest being built, in order, which step 4 extends with each summary
/// built for the first time.
pub(super) struct Entries {
    /// Each table, with the version at which this run wrote it.
    pub(super) written: Written,
    /// The level of each table.
    pub(super) levels: Vec<TableLevel>,
    /// The model of each table; a summary's is its name.
    pub(super) models: Vec<String>,
    /// The logical names the manifest must hold, in order (INV-01).
    pub(super) expected: Vec<String>,
}

/// Step 4 on the `version` committed in step 2: plans the summaries to build, runs each
/// build, writes the results with `replace` and commits them in one more snapshot, then runs
/// each summary's check on that snapshot (MG-REQ-0237.6). A build or check that does not run
/// to completion is omitted (MG-REQ-0237.9). Under `strict_integrity`, a summary check that
/// returned rows blocks the publication (MG-REQ-0237.8).
///
/// Returns the version the manifest pins, the new snapshot when a summary was committed
/// (MG-REQ-0258.2), and what step 6 needs.
pub(super) fn step4(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    verified: &Verified,
    entries: &mut Entries,
    restored: &Restored,
) -> Result<(VersionRef, Summaries), Stop> {
    let written: BTreeSet<String> = entries
        .written
        .iter()
        .filter(|(_, at)| at.is_some())
        .map(|(table, _)| table.name.clone())
        .collect();
    let plans = checks
        .plan_summaries(version, verified, &written)
        .map_err(PublishError::check(STEP))?;
    let mut summaries = Summaries::default();
    let rows = build(stage, checks, version, plans, &mut summaries)?;
    if rows.is_empty() {
        return Ok((version.clone(), summaries));
    }
    proceed(stage)?;
    let names = rows.iter().map(|(plan, _)| plan.name.clone());
    extend_record(stage, restored, names)?;
    for (plan, built) in &rows {
        let writing = text!("publish-to-write", table = &plan.name);
        gold.write(&plan.name, WriteMode::Replace, built.stream())
            .map_err(PublishError::gold(stage.location, STEP, writing))?;
    }
    let committing = text!("publish-to-commit");
    let snapshot = gold
        .commit()
        .map_err(PublishError::gold(stage.location, STEP, committing))?;
    for (plan, built) in rows {
        entries.add(&plan, built.count(), &snapshot)?;
        verify(stage, checks, &snapshot, plan, &mut summaries)?;
    }
    if stage.strict_integrity
        && let Some(failure) = summaries.strict().strict_failure()
    {
        return Err(PublishError::Check {
            step: STEP,
            failure,
        }
        .into());
    }
    Ok((snapshot, summaries))
}

/// Runs the build of each of `plans` on `version`; a build that does not run to completion
/// is omitted (MG-REQ-0237.9).
fn build(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    plans: Vec<SummaryPlan>,
    summaries: &mut Summaries,
) -> Result<Vec<(SummaryPlan, SummaryRows)>, Stop> {
    let mut rows = Vec::new();
    for plan in plans {
        proceed(stage)?;
        match checks
            .build_summary(version, &plan)
            .map_err(PublishError::check(STEP))?
        {
            Ok(built) => rows.push((plan, built)),
            Err(cause) => summaries.omit(&plan, cause, true),
        }
    }
    Ok(rows)
}

/// Runs the check of the summary of `plan`, committed at `snapshot`. When its base lists no
/// period, the summary is empty, its check does not run and it is omitted from the state
/// (MG-REQ-0237.5).
fn verify(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    snapshot: &VersionRef,
    plan: SummaryPlan,
    summaries: &mut Summaries,
) -> Result<(), Stop> {
    let (status, failing_rows) = if plan.range.is_none() {
        summaries.withdrawn.insert(plan.name.clone());
        (None, 0)
    } else {
        proceed(stage)?;
        match checks
            .check_summary(snapshot, &plan)
            .map_err(PublishError::check(STEP))?
        {
            Ok(0) => (Some(CheckStatus::Passed), 0),
            Ok(rows) => (Some(CheckStatus::Failed), rows),
            Err(cause) => {
                summaries.omit(&plan, cause, false);
                (None, 0)
            }
        }
    };
    summaries.built.push(BuiltSummary {
        plan,
        status,
        failing_rows,
    });
    Ok(())
}

impl Summaries {
    /// Omits the summary of `plan` from the state, its build or its check having not run to
    /// completion for `cause`.
    fn omit(&mut self, plan: &SummaryPlan, cause: OmitCause, build: bool) {
        self.withdrawn.insert(plan.name.clone());
        self.omitted.push(OmittedCheck {
            check_id: plan.check.check_id.clone(),
            target: plan.name.clone(),
            cause,
            build,
        });
    }

    /// The summary checks that ran, as the results `strict_integrity` decides on.
    fn strict(&self) -> Integrity {
        let results = self
            .built
            .iter()
            .filter_map(|built| {
                let status = built.status?;
                let check = &built.plan.check;
                Some(CheckResult {
                    check_id: check.check_id.clone(),
                    target: built.plan.name.clone(),
                    kind: check.kind,
                    definition_hash: check.definition_hash.clone(),
                    sources: check.sources.clone(),
                    status,
                    failing_rows: built.failing_rows,
                })
            })
            .collect();
        Integrity {
            results,
            omitted: Vec::new(),
        }
    }
}

impl Entries {
    /// Marks the summary of `plan`, with `rows` rows, as written at `snapshot`; a summary built
    /// for the first time joins the manifest after the other tables, at the level of its base
    /// (MG-REQ-0237.7).
    fn add(
        &mut self,
        plan: &SummaryPlan,
        rows: usize,
        snapshot: &VersionRef,
    ) -> Result<(), PublishError> {
        let rows = i64::try_from(rows).unwrap_or(i64::MAX);
        if let Some((entry, at)) = self
            .written
            .iter_mut()
            .find(|(entry, _)| entry.name == plan.name)
        {
            entry.row_count = Some(rows);
            reset_quality(entry);
            *at = Some(snapshot.clone());
            return Ok(());
        }
        let Some(index) = self
            .written
            .iter()
            .position(|(entry, _)| entry.name == plan.base)
        else {
            return Err(no_base(plan));
        };
        let (base, _) = &self.written[index];
        let mut entry = base.clone();
        entry.name.clone_from(&plan.name);
        entry.physical.clone_from(&plan.name);
        // It is the result of no model, so a later run keeps it (MG-REQ-0712, MG-REQ-0211.2).
        entry.definition = None;
        entry.fingerprint = None;
        entry.row_count = Some(rows);
        reset_quality(&mut entry);
        let level = self
            .levels
            .get(index)
            .copied()
            .ok_or_else(|| no_base(plan))?;
        self.written.push((entry, Some(snapshot.clone())));
        self.levels.push(level);
        self.models.push(plan.name.clone());
        self.expected.push(plan.name.clone());
        Ok(())
    }
}

/// A summary's `quality`: `passed`, with no test (MG-REQ-0237.7).
fn reset_quality(entry: &mut Table) {
    entry.quality.status = QualityStatus::Passed;
    entry.quality.passed = 0;
    entry.quality.warned = 0;
    entry.quality.failed = 0;
}

/// After step 5: each summary built carries the `health` and `freshness` of its base, and a
/// `quality` of `passed` with no test (MG-REQ-0237.7).
pub(super) fn follow_bases(tables: &mut [Table], summaries: &Summaries) {
    for built in &summaries.built {
        let Some(base) = tables.iter().find(|table| table.name == built.plan.base) else {
            continue;
        };
        let (health, freshness) = (base.health.clone(), base.freshness.clone());
        if let Some(table) = tables
            .iter_mut()
            .find(|table| table.name == built.plan.name)
        {
            table.health = health;
            table.freshness = freshness;
            reset_quality(table);
        }
    }
}

/// The failure of a summary whose base is not a table of the manifest: a defect of Mergus.
fn no_base(plan: &SummaryPlan) -> PublishError {
    PublishError::Check {
        step: STEP,
        failure: StepFailure {
            rule: None,
            name: plan.name.clone(),
            code: Some("MG-1304"),
            message: text!("publish-no-base", base = &plan.base, summary = &plan.name),
        },
    }
}
