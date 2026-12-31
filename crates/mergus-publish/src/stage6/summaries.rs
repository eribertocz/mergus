//! Step 4 of stage 6 for a run: the summaries planned from the checks of kind `summary`,
//! each built by its check's `build` and verified by its check (MG-REQ-0237).

use mergus_contracts::{Text, Told, text};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::array::{AsArray, RecordBatch};
use arrow::compute::filter_record_batch;
use mergus_adapter::VersionRef;
use mergus_catalog::{
    DocumentId, DocumentKind, Partitioning, PeriodVersion, aggregate_builds, build_definition,
    partition_versions,
};
use mergus_menura::{Check, Grain, bind_summary, summary_range};
use mergus_plan::StepFailure;
use mergus_ports::{DatabaseConnection, PortError, SqlText, quote_identifier, sql};
use serde_json::Value;

use super::checks::ProjectChecks;
use super::partitions::{Partitioned, partition_by, partitioning};
use super::place::Place;
use super::{INTERNAL, failure};
use crate::publish::{Ended, count_rows, timed};
use crate::{
    CheckSession, OmitCause, SUMMARY_GRAIN, SUMMARY_MEMBER_MISSING, SummaryPlan, SummaryRows,
};

/// The base of a summary, partitioned by `column` at `grain`.
struct Base<'a> {
    /// Its logical name.
    name: &'a str,
    /// Where it is read.
    place: Place<'a>,
    /// Its partition column.
    column: &'a str,
    /// The grain of its periods.
    grain: Grain,
    /// Whether this publication wrote it.
    written: bool,
}

/// The column that tells a row of a summary's build from the row that pads an empty one.
const PRESENT: &str = "mergus_summary_row";

/// What the previous `catalog_state` says, read once per step.
pub(super) struct PreviousState {
    /// The `aggregate_build` of each summary, by name.
    pub(super) builds: BTreeMap<String, Value>,
    /// The period tokens of each partitioned relation, by name.
    pub(super) partitions: BTreeMap<String, Vec<PeriodVersion>>,
}

impl ProjectChecks<'_> {
    /// The `catalog_state` the previous manifest names, when it can be read.
    pub(super) fn previous_state(&self) -> PreviousState {
        let state = self.previous.and_then(|manifest| {
            let id = DocumentId {
                origin: manifest.state_document_id.origin.clone(),
                snapshot: manifest.state_document_id.snapshot.clone(),
            };
            let bytes = self.catalog.read_document(DocumentKind::State, &id).ok()?;
            serde_json::from_slice::<Value>(&bytes).ok()
        });
        PreviousState {
            builds: state.as_ref().map(aggregate_builds).unwrap_or_default(),
            partitions: state.as_ref().map(partition_versions).unwrap_or_default(),
        }
    }

    /// The `data_token` of `name` in the previous manifest, when its table was in the same gold
    /// then: the tokens of two golds are not of one sequence.
    pub(super) fn previous_token(&self, name: &str) -> Option<&str> {
        let previous = self
            .previous
            .filter(|_| !self.tables.crossed.contains(name))?;
        let mut tables = previous.tables.iter();
        tables
            .find(|table| table.name == name)?
            .data_token
            .as_deref()
    }

    /// The period tokens of `name` in the `previous` state, under the condition of
    /// [`Self::previous_token`].
    pub(super) fn previous_periods<'p>(
        &self,
        previous: &'p PreviousState,
        name: &str,
    ) -> &'p [PeriodVersion] {
        let periods = previous.partitions.get(name);
        let periods = periods.filter(|_| !self.tables.crossed.contains(name));
        periods.map_or(&[], Vec::as_slice)
    }

    /// Step 4: the summaries to build on `version` (MG-REQ-0237.4). Every summary check is
    /// first checked for its members (MG-REQ-0237.2) and its base's grain (MG-REQ-0237.5).
    pub(super) fn summary_plans(
        &self,
        version: &VersionRef,
        checks: &[Check],
        written: &BTreeSet<String>,
    ) -> Result<Vec<SummaryPlan>, StepFailure> {
        let previous = self.previous_state();
        let mut connection = self.gold.session.connection();
        connection.interrupt_on(self.ports.cancel);
        let mut plans = Vec::new();
        for check in checks.iter().filter(|check| check.is_summary()) {
            let summary = check
                .summary()
                .map_err(|error| failure(&check.target, SUMMARY_MEMBER_MISSING, error.text()))?;
            let (column, grain) = self.base_grain(check, summary.base, summary.coverage_grain)?;
            let built = previous.builds.get(summary.name).and_then(build_definition);
            let base_written = written.contains(summary.base);
            if !base_written && built == Some(check.definition_hash.as_str()) {
                continue;
            }
            let base = Base {
                name: summary.base,
                place: self.tables.place(summary.base),
                column: &column,
                grain,
                written: base_written,
            };
            let partitions =
                self.base_partitions(connection.as_mut(), &base, version, &previous)?;
            let range = summary_range(
                grain,
                summary.coverage_grain,
                partitions
                    .versions
                    .iter()
                    .map(|version| version.period.as_str()),
            )
            .map_err(|error| failure(summary.name, INTERNAL, error.text()))?;
            plans.push(SummaryPlan {
                check: check.clone(),
                name: summary.name.to_owned(),
                base: summary.base.to_owned(),
                range,
                built_from: partitions.versions,
            });
        }
        Ok(plans)
    }

    /// The `partitions` of `base` in the `catalog_state` being built at `version`
    /// (MG-REQ-0218.3), as step 6 builds them.
    fn base_partitions(
        &self,
        connection: &mut dyn DatabaseConnection,
        base: &Base<'_>,
        version: &VersionRef,
        previous: &PreviousState,
    ) -> Result<Partitioning, StepFailure> {
        let token = if base.written {
            Some(version.as_str())
        } else {
            self.previous_token(base.name)
        };
        let Some(token) = token else {
            let message = text!("publish-base-no-token", table = base.name);
            return Err(failure(base.name, INTERNAL, message));
        };
        let table = Partitioned {
            place: base.place,
            staged: &|table| self.gold.session.staged(table),
            column: base.column,
            grain: base.grain,
            token,
            written: base.written,
            previous: self.previous_periods(previous, base.name),
        };
        partitioning(connection, &table, version)
            .map_err(|message| self.storage(base.name, text!("publish-to-be-read"), message))
    }

    /// The `partition_by` of the summary's base, whose grain must group exactly into the
    /// coverage grain (MG-REQ-0237.5).
    fn base_grain(
        &self,
        check: &Check,
        base: &str,
        coverage: Grain,
    ) -> Result<(String, Grain), StepFailure> {
        let model = self
            .tables
            .planned
            .iter()
            .find(|table| table.name == base)
            .map(|table| table.model.as_str());
        let partitioned = model.and_then(|model| partition_by(self.read, model));
        let fail = |reason: Text| {
            let message = text!(
                "publish-summary-not-built",
                summary = &check.target,
                check = &check.check_id,
                reason
            );
            failure(&check.target, SUMMARY_GRAIN, message)
        };
        let Some((column, grain)) = partitioned else {
            return Err(fail(text!(
                "publish-base-no-partitions",
                base,
                coverage = coverage.name()
            )));
        };
        if !grain.groups_into(coverage) {
            return Err(fail(text!(
                "publish-grain-mismatch",
                grain = grain.name(),
                base,
                coverage = coverage.name()
            )));
        }
        Ok((column, grain))
    }

    /// Step 4: runs the build of `plan` on `version`, on a session where each gold table reads
    /// its version (MG-REQ-0237.6). The result has exactly `build.columns`, in that order
    /// (MG-REQ-0237.1); with no period in its base, it has no row.
    pub(super) fn run_build(
        &self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<SummaryRows, OmitCause>, StepFailure> {
        let summary = plan
            .check
            .summary()
            .map_err(|error| failure(&plan.name, SUMMARY_MEMBER_MISSING, error.text()))?;
        let params =
            bind_summary(&summary.build.parameters, plan.range.as_ref()).map_err(|error| {
                failure(
                    &plan.name,
                    INTERNAL,
                    text!("publish-internal", error = &error),
                )
            })?;
        let sql = padded(
            &summary.build.sql,
            &summary.build.columns,
            plan.range.is_none(),
        );
        let ran = self.timed_on(&plan.name, |connection| {
            self.pin(connection, version, None)?;
            connection.query_arrow(&sql, &params)
        })?;
        Ok(ran.and_then(|batches| unpadded(&batches).map_err(OmitCause::Error)))
    }

    /// Step 4: runs the check of `plan` on `version`, which holds its summary, with the same
    /// bindings as its build (MG-REQ-0237.6), and returns the number of rows it returned.
    pub(super) fn run_summary_check(
        &self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<i64, OmitCause>, StepFailure> {
        let params =
            bind_summary(&plan.check.parameters, plan.range.as_ref()).map_err(|error| {
                failure(
                    &plan.name,
                    INTERNAL,
                    text!("publish-internal", error = &error),
                )
            })?;
        self.timed_on(&plan.name, |connection| {
            self.pin(connection, version, Some(&plan.name))?;
            count_rows(connection, &SqlText::external(&plan.check.sql), &params)
        })
    }

    /// Runs `query` on a new gold connection under the time limit of MG-REQ-0235.2.
    fn timed_on<T>(
        &self,
        name: &str,
        query: impl FnOnce(&mut dyn DatabaseConnection) -> Result<T, PortError>,
    ) -> Result<Result<T, OmitCause>, StepFailure> {
        let mut connection = self.gold.session.connection();
        connection.interrupt_on(self.ports.cancel);
        let mut session = CheckSession {
            connection: connection.as_mut(),
            clock: self.ports.clock,
            cancel: self.ports.cancel,
        };
        match timed(&mut session, query) {
            Ok(value) => Ok(Ok(value)),
            Err(Ended::Omitted(cause)) => Ok(Err(cause)),
            Err(Ended::Cancelled) => Err(failure(name, INTERNAL, PortError::Cancelled.text())),
        }
    }
}

/// The build query `sql`, unchanged inside, giving exactly `columns` in order and one more,
/// [`PRESENT`], true on each of its rows; a row whose [`PRESENT`] is false pads an empty
/// result so that its types are known. With `empty`, it gives no row of its own.
fn padded(sql: &str, columns: &[String], empty: bool) -> SqlText {
    let inner = SqlText::external(sql.trim_end().trim_end_matches(';'));
    let selected = columns
        .iter()
        .map(|column| sql!("build.{column}", column = quote_identifier(column)));
    let present = quote_identifier(PRESENT);
    let limit = if empty { sql!(" LIMIT 0") } else { sql!("") };
    sql!(
        "SELECT {selected}, build.{present} IS NOT NULL AS {present} FROM (SELECT 1) AS pad \
         LEFT JOIN (SELECT *, TRUE AS {present} FROM ({inner}) AS summary{limit}) AS build \
         ON TRUE",
        present,
        inner,
        limit,
        selected = SqlText::join(selected, &sql!(", "))
    )
}

/// The rows of `batches` whose last column is true, without that column.
fn unpadded(batches: &[RecordBatch]) -> Result<SummaryRows, Text> {
    let first = batches
        .first()
        .ok_or_else(|| text!("publish-build-no-schema"))?;
    let width = first.num_columns().saturating_sub(1);
    let indices: Vec<usize> = (0..width).collect();
    let schema = Arc::new(
        first
            .schema()
            .project(&indices)
            .map_err(|error| Text::verbatim(error.to_string()))?,
    );
    let mut rows = Vec::new();
    for batch in batches {
        let present = batch
            .column(width)
            .as_boolean_opt()
            .ok_or_else(|| text!("publish-marker-not-boolean"))?;
        let kept = filter_record_batch(batch, present)
            .map_err(|error| Text::verbatim(error.to_string()))?;
        let kept = kept
            .project(&indices)
            .map_err(|error| Text::verbatim(error.to_string()))?;
        if kept.num_rows() > 0 {
            rows.push(kept);
        }
    }
    Ok(SummaryRows {
        schema,
        batches: rows,
    })
}

#[cfg(test)]
mod tests {
    use super::padded;

    #[test]
    fn padded_query_selects_the_columns_in_order() {
        let sql = padded(
            "SELECT 1 AS b, 2 AS a;",
            &["a".to_owned(), "b".to_owned()],
            false,
        );
        assert!(sql.as_str().contains("build.\"a\", build.\"b\""));
        assert!(
            sql.as_str()
                .contains("FROM (SELECT 1 AS b, 2 AS a) AS summary)")
        );
    }
}
