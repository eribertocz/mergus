//! The PII decisions of a table, applied to its rows between reading the source and writing
//! raw, from the first load (MG-REQ-1031, MG-REQ-1033).

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch, StringArray};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use mergus_ports::ResultColumn;
use mergus_project::Source;
use mergus_security::{NormalForm, PiiDecision, PiiDecisions, PiiKey, detect};
use mergus_source::{Chunk, ColumnChange, SchemaChange, SourceColumn};

use crate::load_error::LoadError;
use crate::raw_rows::METADATA;

/// The most values of a column the detector samples to choose the form of the short
/// decision `"pseudonymize"` (MG-REQ-1033.2).
const SAMPLE: usize = 100;

/// The decisions of one table, with the key of its pseudonyms.
pub(crate) struct TablePii<'a> {
    source_name: String,
    table: String,
    decisions: BTreeMap<String, PiiDecision>,
    key: Option<&'a PiiKey>,
    /// The form of each pseudonymized column, once known.
    forms: BTreeMap<String, NormalForm>,
}

impl<'a> TablePii<'a> {
    /// The decisions of `table` of `source`, pseudonymized with `key`.
    ///
    /// # Errors
    ///
    /// Fails with [`LoadError::NoPiiKey`] when a decision pseudonymizes and `key` is `None`
    /// (MG-REQ-1033.1).
    pub(crate) fn of(
        source: &Source,
        table: &str,
        key: Option<&'a PiiKey>,
    ) -> Result<Self, LoadError> {
        let decisions = PiiDecisions::of(source).table(table);
        let forms = decisions
            .iter()
            .filter_map(|(column, decision)| match decision {
                PiiDecision::Pseudonymize(Some(form)) => Some((column.clone(), *form)),
                _ => None,
            })
            .collect();
        let pseudonymizes = decisions
            .values()
            .any(|decision| matches!(decision, PiiDecision::Pseudonymize(_)));
        if pseudonymizes && key.is_none() {
            return Err(LoadError::NoPiiKey);
        }
        Ok(Self {
            source_name: source.name.clone(),
            table: table.to_owned(),
            decisions,
            key,
            forms,
        })
    }

    /// The columns not read: those decided `block`.
    pub(crate) fn blocked(&self) -> Vec<String> {
        self.decided(|decision| decision == PiiDecision::Block)
    }

    /// The columns read as text to be pseudonymized.
    pub(crate) fn pseudonymized(&self) -> Vec<String> {
        self.decided(|decision| matches!(decision, PiiDecision::Pseudonymize(_)))
    }

    fn decided(&self, wanted: impl Fn(PiiDecision) -> bool) -> Vec<String> {
        self.decisions
            .iter()
            .filter(|(_, decision)| wanted(**decision))
            .map(|(column, _)| column.clone())
            .collect()
    }

    /// Checks that the source table has every decided column (MG-REQ-1031.1). A column the
    /// last load wrote to raw, now missing, is a breaking change (MG-REQ-0407.2, `MG-0405`);
    /// any other is `MG-1005`.
    ///
    /// # Errors
    ///
    /// Fails with [`LoadError::SchemaChange`] or [`LoadError::MissingPiiColumn`].
    pub(crate) fn check(
        &self,
        columns: &[SourceColumn],
        current: Option<&RecordBatch>,
    ) -> Result<(), LoadError> {
        let Some(missing) = self
            .decisions
            .keys()
            .find(|column| !columns.iter().any(|known| &known.name == *column))
        else {
            return Ok(());
        };
        let written = current.and_then(|rows| rows.schema().field_with_name(missing).ok().cloned());
        if let Some(field) = written {
            return Err(LoadError::SchemaChange(SchemaChange {
                source_name: self.source_name.clone(),
                table: self.table.clone(),
                changes: vec![ColumnChange {
                    column: missing.clone(),
                    old_type: field.data_type().to_string(),
                    new_type: None,
                }],
            }));
        }
        Err(LoadError::MissingPiiColumn {
            source_name: self.source_name.clone(),
            table: self.table.clone(),
            column: missing.clone(),
        })
    }

    /// `chunk` with its blocked columns dropped and its pseudonymized ones replaced.
    pub(crate) fn chunk(&mut self, chunk: Chunk) -> Result<Chunk, ArrowError> {
        if self.decisions.is_empty() {
            return Ok(chunk);
        }
        let rows = chunk
            .rows
            .iter()
            .map(|batch| self.batch(batch))
            .collect::<Result<_, _>>()?;
        let deleted = chunk
            .deleted
            .iter()
            .map(|batch| self.batch(batch))
            .collect::<Result<_, _>>()?;
        Ok(Chunk {
            rows,
            deleted,
            last: chunk.last,
        })
    }

    /// `batch` with its blocked columns dropped and each pseudonymized column replaced by
    /// the pseudonyms of its text, a `VARCHAR` column of the same name (MG-REQ-1033.3).
    fn batch(&mut self, batch: &RecordBatch) -> Result<RecordBatch, ArrowError> {
        let mut fields = Vec::new();
        let mut columns: Vec<ArrayRef> = Vec::new();
        for (field, column) in batch.schema().fields().iter().zip(batch.columns()) {
            match self.decisions.get(field.name()) {
                Some(PiiDecision::Block) => {}
                Some(PiiDecision::Pseudonymize(_)) => {
                    let text = cast(column, &DataType::Utf8)?;
                    let text = text.as_string::<i32>();
                    let form = self.form(field.name(), text);
                    let key = self.key.ok_or_else(|| {
                        ArrowError::InvalidArgumentError("no `pii_key`".to_owned())
                    })?;
                    let pseudonyms: StringArray = text
                        .iter()
                        .map(|value| key.pseudonym(form, value))
                        .collect();
                    fields.push(Arc::new(Field::new(field.name(), DataType::Utf8, true)));
                    columns.push(Arc::new(pseudonyms));
                }
                _ => {
                    fields.push(Arc::clone(field));
                    columns.push(Arc::clone(column));
                }
            }
        }
        RecordBatch::try_new(Arc::new(Schema::new(fields)), columns)
    }

    /// The form of the pseudonymized `column`: its declared one, else the one the detector
    /// gives from its name and a sample of `values`, kept for the rest of the load once the
    /// name or a non-empty sample decided it (MG-REQ-1033.2).
    fn form(&mut self, column: &str, values: &StringArray) -> NormalForm {
        if let Some(form) = self.forms.get(column) {
            return *form;
        }
        let sample: Vec<&str> = values.iter().flatten().take(SAMPLE).collect();
        let form = NormalForm::for_kind(detect(column, &sample));
        if !sample.is_empty() || mergus_security::detect_name(column).is_some() {
            self.forms.insert(column.to_owned(), form);
        }
        form
    }
}

/// The columns of a raw table of `table` of `source`, as the source gives `columns`: without
/// its blocked columns, and its pseudonymized ones as `VARCHAR` (MG-REQ-1031.3).
pub(crate) fn raw_columns(
    source: &Source,
    table: &str,
    columns: Vec<ResultColumn>,
) -> Vec<ResultColumn> {
    let decisions = PiiDecisions::of(source).table(table);
    columns
        .into_iter()
        .filter_map(|column| match decisions.get(&column.name) {
            _ if METADATA.contains(&column.name.as_str()) => Some(column),
            Some(PiiDecision::Block) => None,
            Some(PiiDecision::Pseudonymize(_)) => Some(ResultColumn {
                name: column.name,
                data_type: "VARCHAR".to_owned(),
            }),
            _ => Some(column),
        })
        .collect()
}
