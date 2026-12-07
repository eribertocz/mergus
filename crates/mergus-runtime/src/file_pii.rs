//! The PII decisions of a file table, applied while its files are read, from the first load
//! (MG-REQ-1031, MG-REQ-1033): a blocked column is not read, a pseudonymized one is read as
//! `VARCHAR` and replaced by its pseudonyms before raw is written.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use mergus_security::{NormalForm, PiiDecision, PiiDecisions, PiiKey};

use crate::file_error::FileLoadError;
use crate::file_load::FileLoad;

/// A pseudonymized column of a file: its raw name and the form its values are normalized by.
pub(crate) type Pseudonymized = (String, Option<NormalForm>);

/// The decisions of one file table, by raw column name (MG-REQ-0455.5), with the key of its
/// pseudonyms.
pub(crate) struct FilePii<'a> {
    source_name: String,
    table: String,
    decisions: BTreeMap<String, PiiDecision>,
    key: Option<&'a PiiKey>,
}

impl<'a> FilePii<'a> {
    /// The decisions of the table of `load`.
    ///
    /// # Errors
    ///
    /// Fails with [`FileLoadError::NoPiiKey`] when a decision pseudonymizes and the load has
    /// no `pii_key` (MG-REQ-1033.1).
    pub(crate) fn of(load: &FileLoad<'a>) -> Result<Self, FileLoadError> {
        let decisions = PiiDecisions::of(load.source).table(&load.table.name);
        let pseudonymizes = decisions
            .values()
            .any(|decision| matches!(decision, PiiDecision::Pseudonymize(_)));
        if pseudonymizes && load.pii_key.is_none() {
            return Err(FileLoadError::NoPiiKey);
        }
        Ok(Self {
            source_name: load.source.name.clone(),
            table: load.table.name.clone(),
            decisions,
            key: load.pii_key,
        })
    }

    /// Whether the raw column `name` is decided `block`.
    pub(crate) fn blocked(&self, name: &str) -> bool {
        self.decisions.get(name) == Some(&PiiDecision::Block)
    }

    /// The form of the raw column `name` when it is decided `pseudonymize`.
    pub(crate) fn pseudonymized(&self, name: &str) -> Option<Option<NormalForm>> {
        match self.decisions.get(name) {
            Some(PiiDecision::Pseudonymize(form)) => Some(*form),
            _ => None,
        }
    }

    /// Checks that `file`, whose raw column names are `names`, has every decided column
    /// (MG-REQ-1031.1).
    ///
    /// # Errors
    ///
    /// Fails with [`FileLoadError::MissingPiiColumn`], `MG-1005`, naming the first decided
    /// column the file lacks.
    pub(crate) fn check(&self, file: &str, names: &[String]) -> Result<(), FileLoadError> {
        let missing = self
            .decisions
            .keys()
            .find(|column| !names.iter().any(|name| name == *column));
        match missing {
            Some(column) => Err(FileLoadError::MissingPiiColumn {
                source_name: self.source_name.clone(),
                table: self.table.clone(),
                column: column.clone(),
                file: file.to_owned(),
            }),
            None => Ok(()),
        }
    }

    /// `batch`, whose columns are named by their raw names, with each column of `columns`,
    /// read as DuckDB's `VARCHAR`, replaced by the pseudonyms of its values (MG-REQ-1033).
    pub(crate) fn batch(
        &self,
        batch: &RecordBatch,
        columns: &[Pseudonymized],
    ) -> Result<RecordBatch, ArrowError> {
        if columns.is_empty() {
            return Ok(batch.clone());
        }
        let mut fields = Vec::new();
        let mut arrays: Vec<ArrayRef> = Vec::new();
        for (field, column) in batch.schema().fields().iter().zip(batch.columns()) {
            let Some((_, form)) = columns.iter().find(|(raw, _)| raw == field.name()) else {
                fields.push(Arc::clone(field));
                arrays.push(Arc::clone(column));
                continue;
            };
            let (Some(key), Some(text)) = (self.key, column.as_string_opt::<i32>()) else {
                return Err(ArrowError::InvalidArgumentError(format!(
                    "column `{}` was not read as VARCHAR, or no `pii_key`",
                    field.name()
                )));
            };
            let pseudonyms: StringArray = text
                .iter()
                .map(|value| key.pseudonym(*form, value))
                .collect();
            fields.push(Arc::new(Field::new(field.name(), DataType::Utf8, true)));
            arrays.push(Arc::new(pseudonyms));
        }
        RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)
    }
}
