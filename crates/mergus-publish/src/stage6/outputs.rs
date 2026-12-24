//! The quality outputs of step 1 of stage 6 besides the tests: the sample of the rows each
//! failing test reads (MG-REQ-0815), the profile of every column of every candidate
//! (MG-REQ-0818) and the monitors of every published table (MG-REQ-0817).

use std::collections::{BTreeMap, BTreeSet};

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_adapter_ducklake::storage_type;
use mergus_plan::StepFailure;
use mergus_ports::{Clock, DatabaseConnection};
use mergus_project::ReadProject;
use mergus_quality::{
    DEFAULT_FAILING_ROWS_SAMPLE, Gate, Monitor, ProfileColumn, QualityQuery, Scope, TestResult,
    compile_profile, compile_sample, freshness, has_min_max, profile_scope, volume,
};
use mergus_security::{PiiKey, PiiLabel, TableLabels};
use serde_json::{Map, Value};

use super::candidate::Rows;
use super::record::{ColumnProfile, QualityRecord, QualityRecorder};
use super::tables::PlanTable;
use super::{INTERNAL, failure};
use crate::{GOLD_STORAGE, ProjectPii, TableTests, test_candidates};

/// What the quality outputs of a run need besides the session of its tests.
pub(super) struct Outputs<'a> {
    /// Where they are reported.
    pub(super) recorder: &'a dyn QualityRecorder,
    /// The PII labels of the project's tables.
    pub(super) labels: Option<&'a ProjectPii>,
    /// The key of the pseudonyms of the environment (MG-REQ-1033).
    pub(super) pii_key: Option<&'a PiiKey>,
    /// The most failing rows sampled per test (MG-REQ-0815.1).
    pub(super) sample: u32,
    /// The run's start time, in microseconds since 1970-01-01 00:00:00 UTC.
    pub(super) run_time: i64,
}

/// The most failing rows the project of `read` samples per test (MG-REQ-0815.1).
pub(super) fn sample(read: &ReadProject) -> u32 {
    let declared = read.configuration.failing_rows_sample();
    declared.unwrap_or(DEFAULT_FAILING_ROWS_SAMPLE)
}

/// The time `clock` gives, in microseconds since 1970-01-01 00:00:00 UTC.
pub(super) fn run_time(clock: &dyn Clock) -> i64 {
    let nanos = clock.now().unix_nanos();
    i64::try_from(nanos.div_euclid(1_000)).unwrap_or(i64::MAX)
}

impl Outputs<'_> {
    /// Reports `record`.
    ///
    /// # Errors
    ///
    /// Fails, naming `model`, when the recorder cannot record it.
    pub(super) fn record(&self, model: &str, record: QualityRecord<'_>) -> Result<(), StepFailure> {
        self.recorder.record(record).map_err(|message| {
            failure(
                model,
                INTERNAL,
                format!("a quality output cannot be recorded: {message}"),
            )
        })
    }

    /// Runs `tests` on `connection` and reports each result as it ends, then samples the
    /// rows each failing test reads (MG-REQ-0813.2, MG-REQ-0815).
    ///
    /// # Errors
    ///
    /// Fails, naming the model, when its tests cannot run, or a result or a sample cannot be
    /// read or recorded.
    pub(super) fn tests(
        &self,
        connection: &mut dyn DatabaseConnection,
        tests: &[TableTests<'_>],
    ) -> Result<Gate, StepFailure> {
        let mut unrecorded = None;
        let gate = test_candidates(connection, tests, self.run_time, &mut |result| {
            if unrecorded.is_none() {
                unrecorded = self
                    .record(&result.model, QualityRecord::Test(result))
                    .err();
            }
        })?;
        if let Some(failure) = unrecorded {
            return Err(failure);
        }
        for table in tests {
            let results: Vec<&TestResult> = gate
                .results()
                .iter()
                .filter(|result| result.model == table.model)
                .collect();
            self.samples(connection, table, &results)?;
        }
        Ok(gate)
    }

    /// After the tests that `gate` judged: the profile of every candidate of `written`, then,
    /// when no test blocks, the monitors of every gold table of `planned`, whose row count is
    /// that of its candidate or of its entry in the current manifest (MG-REQ-0817.1,
    /// MG-REQ-0818.1).
    ///
    /// # Errors
    ///
    /// Fails, naming the model, when a profile cannot be read or an output recorded.
    pub(super) fn after_tests(
        &self,
        connection: &mut dyn DatabaseConnection,
        planned: &[PlanTable],
        written: &[(&PlanTable, &Rows)],
        gate: &Gate,
    ) -> Result<(), StepFailure> {
        let mut counts = BTreeMap::new();
        for (table, rows) in written {
            let count = self.profile(connection, &table.model, rows, &Scope::Full)?;
            counts.insert(table.model.as_str(), count);
        }
        if gate.blocks() {
            return Ok(());
        }
        for table in planned {
            let count = counts
                .get(table.model.as_str())
                .copied()
                .or_else(|| table.previous.as_ref().and_then(|entry| entry.row_count));
            self.monitors(&table.model, count)?;
        }
        Ok(())
    }

    /// The labels of `column` of `model`.
    fn labels(&self, model: &str, column: &str) -> BTreeSet<PiiLabel> {
        self.labels
            .and_then(|labels| labels.labels(model))
            .map(|labels: &TableLabels| labels.of(column))
            .unwrap_or_default()
    }

    /// Samples the failing rows of each row-level test of `table` that `results`, its
    /// results in order, found failing (MG-REQ-0815.2).
    ///
    /// # Errors
    ///
    /// Fails, naming the model, when a sample cannot be compiled or read.
    pub(super) fn samples(
        &self,
        connection: &mut dyn DatabaseConnection,
        table: &TableTests<'_>,
        results: &[&TestResult],
    ) -> Result<(), StepFailure> {
        for (entry, result) in table.checks.iter().zip(results) {
            if result.failing_rows == 0 {
                continue;
            }
            let compiled = compile_sample(
                &table.relation,
                &entry.check.test,
                &table.scope,
                table.key,
                self.sample,
            )
            .map_err(|error| failure(table.model, INTERNAL, error.to_string()))?;
            let Some(query) = compiled else {
                continue;
            };
            let batches = run(connection, &query, self.run_time, table)?;
            let rows = self.sampled(table.model, &query.columns, &batches)?;
            if !rows.is_empty() {
                let record = QualityRecord::FailingRows {
                    model: table.model,
                    test: &entry.text,
                    rows: &rows,
                };
                self.record(table.model, record)?;
            }
        }
        Ok(())
    }

    /// The rows of a sample of `model`, each a JSON object with one member per column of
    /// `columns`: a `pii` column holds the pseudonym of its value, without a normal form
    /// (MG-REQ-0815.3, MG-REQ-0815.4).
    fn sampled(
        &self,
        model: &str,
        columns: &[String],
        batches: &[RecordBatch],
    ) -> Result<Vec<Map<String, Value>>, StepFailure> {
        let pii: Vec<bool> = columns
            .iter()
            .map(|column| self.labels(model, column).contains(&PiiLabel::Pii))
            .collect();
        let mut rows = Vec::new();
        for batch in batches {
            let texts = (0..batch.num_columns())
                .map(|index| text_column(batch, index, model))
                .collect::<Result<Vec<_>, _>>()?;
            for row in 0..batch.num_rows() {
                let mut object = Map::new();
                for ((column, texts), pii) in columns.iter().zip(&texts).zip(&pii) {
                    let value = texts.is_valid(row).then(|| texts.value(row));
                    object.insert(column.clone(), sampled_value(*pii, self.pii_key, value));
                }
                rows.push(object);
            }
        }
        Ok(rows)
    }

    /// Profiles every column of the candidate of `model`, loaded as the table `model`, over
    /// the rows of `scope`, and reports each column (MG-REQ-0818); returns its row count.
    ///
    /// # Errors
    ///
    /// Fails, naming the model, when the profile cannot be read.
    pub(super) fn profile(
        &self,
        connection: &mut dyn DatabaseConnection,
        model: &str,
        rows: &Rows,
        scope: &Scope,
    ) -> Result<i64, StepFailure> {
        let fields = rows.schema.fields();
        let columns: Vec<ProfileColumn<'_>> = fields
            .iter()
            .map(|field| ProfileColumn {
                name: field.name(),
                min_max: storage_type(field.data_type())
                    .is_some_and(|name| has_min_max(name.as_str()))
                    && self.labels(model, field.name()).is_empty(),
            })
            .collect();
        let query = compile_profile(&[model.to_owned()], &columns, scope);
        let batches = connection
            .query_arrow(&query.sql, &query.bind(self.run_time, None))
            .map_err(|error| storage(model, &error.to_string()))?;
        let batch = batches
            .iter()
            .find(|batch| batch.num_rows() > 0)
            .ok_or_else(|| failure(model, INTERNAL, "the profile gave no row".to_owned()))?;
        let row_count = integer(batch, 0, model)?;
        for (index, column) in columns.iter().enumerate() {
            let at = 1 + 4 * index;
            let bound = |offset: usize| -> Result<Option<String>, StepFailure> {
                let texts = text_column(batch, at + offset, model)?;
                Ok(texts.is_valid(0).then(|| texts.value(0).to_owned()))
            };
            let profile = ColumnProfile {
                model: model.to_owned(),
                column: column.name.to_owned(),
                scope: profile_scope(scope),
                row_count,
                null_count: integer(batch, at, model)?,
                distinct_count: integer(batch, at + 1, model)?,
                min_value: bound(2)?,
                max_value: bound(3)?,
            };
            self.record(model, QualityRecord::Profile(&profile))?;
        }
        Ok(row_count)
    }

    /// Runs the volume and freshness monitors of `model`, whose table holds `count` rows,
    /// on its run history (MG-REQ-0817).
    ///
    /// # Errors
    ///
    /// Fails, naming the model, when a result cannot be recorded.
    pub(super) fn monitors(&self, model: &str, count: Option<i64>) -> Result<(), StepFailure> {
        let history = self.recorder.history(model);
        for monitor in Monitor::ALL {
            let result = match monitor {
                Monitor::Volume => volume(model, count, &history.volume),
                Monitor::Freshness => {
                    freshness(model, history.since_publication, &history.freshness)
                }
            };
            self.record(model, QualityRecord::Monitor(&result))?;
        }
        Ok(())
    }
}

/// The value of a sampled column whose text is `value`: the pseudonym of MG-REQ-1033 under
/// `key`, without a normal form, for a column labelled `pii`, null when the key is not set;
/// the text itself otherwise. A null stays null (MG-REQ-0815.3, MG-REQ-0815.4).
fn sampled_value(pii: bool, key: Option<&PiiKey>, value: Option<&str>) -> Value {
    let value = if pii {
        key.and_then(|key| key.pseudonym(None, value))
    } else {
        value.map(str::to_owned)
    };
    value.map_or(Value::Null, Value::String)
}

/// Runs `query` of the tests of `table`.
fn run(
    connection: &mut dyn DatabaseConnection,
    query: &QualityQuery,
    run_time: i64,
    table: &TableTests<'_>,
) -> Result<Vec<RecordBatch>, StepFailure> {
    connection
        .query_arrow(&query.sql, &query.bind(run_time, table.published_rows))
        .map_err(|error| storage(table.model, &error.to_string()))
}

/// The failure of the session of the tests for `model` (MG-REQ-0905.1).
fn storage(model: &str, message: &str) -> StepFailure {
    failure(
        model,
        GOLD_STORAGE,
        format!("the quality outputs cannot be read: {message}"),
    )
}

/// The `VARCHAR` column `index` of `batch`.
fn text_column<'b>(
    batch: &'b RecordBatch,
    index: usize,
    model: &str,
) -> Result<&'b StringArray, StepFailure> {
    batch
        .columns()
        .get(index)
        .and_then(|column| column.as_any().downcast_ref::<StringArray>())
        .ok_or_else(|| {
            failure(
                model,
                INTERNAL,
                "a quality output is not a VARCHAR".to_owned(),
            )
        })
}

/// The `BIGINT` of the first row of the column `index` of `batch`.
fn integer(batch: &RecordBatch, index: usize, model: &str) -> Result<i64, StepFailure> {
    batch
        .columns()
        .get(index)
        .and_then(|column| column.as_any().downcast_ref::<Int64Array>())
        .filter(|column| !column.is_empty() && column.is_valid(0))
        .map(|column| column.value(0))
        .ok_or_else(|| failure(model, INTERNAL, "a count is not a BIGINT".to_owned()))
}

#[cfg(test)]
mod tests {
    use mergus_security::{NormalForm, PiiKey, SecretString};
    use serde_json::Value;

    use super::sampled_value;

    #[test]
    fn mg_req_0815_pii_value_is_its_pseudonym() {
        let key = PiiKey::new(SecretString::from("k".repeat(32))).unwrap();
        let pseudonym = key.pseudonym(None, Some(" Ana@x.org ")).unwrap();
        assert_eq!(
            sampled_value(true, Some(&key), Some(" Ana@x.org ")),
            Value::String(pseudonym.clone())
        );
        // No normal form: the text is hashed exactly as DuckDB casts it.
        assert_ne!(
            key.pseudonym(Some(NormalForm::Email), Some(" Ana@x.org ")),
            Some(pseudonym)
        );
        assert_eq!(sampled_value(true, Some(&key), None), Value::Null);
        assert_eq!(sampled_value(true, None, Some("ana")), Value::Null);
        // A `pseudonymized` or unlabelled column keeps its text.
        assert_eq!(
            sampled_value(false, Some(&key), Some("ab")),
            Value::String("ab".into())
        );
        assert_eq!(sampled_value(false, None, None), Value::Null);
    }
}
