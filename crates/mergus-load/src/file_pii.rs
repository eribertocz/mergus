//! The PII decisions of a file table, applied while its files are read, from the first load
//! (MG-REQ-1031, MG-REQ-1033): a blocked column is not read, a pseudonymized one is read as
//! `VARCHAR` and replaced by its pseudonyms before raw is written.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use mergus_security::{NormalForm, PiiDecision, PiiDecisions, PiiKey, detect_name};

use crate::file_error::FileLoadError;
use crate::file_load::FileLoad;
use crate::file_rows::RawTypes;
use crate::mask::Mask;

/// A pseudonymized column of a file: its raw name and the form its values are normalized by.
pub(crate) type Pseudonymized = (String, Option<NormalForm>);

/// The decisions of one file table, by raw column name (MG-REQ-0455.5), with the key of its
/// pseudonyms.
pub(crate) struct FilePii<'a> {
    source_name: String,
    table: String,
    decisions: BTreeMap<String, PiiDecision>,
    key: Option<&'a PiiKey>,
    /// The raw columns raw has, `None` before the table's first load.
    existing: Option<BTreeSet<String>>,
    /// The new raw columns flagged by their name, in the order they were found.
    named: RefCell<Vec<String>>,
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
            existing: None,
            named: RefCell::new(Vec::new()),
        })
    }

    /// The decisions, with `existing`, the raw columns raw has (`None` before the table's
    /// first load), for the PII detector (MG-REQ-0406).
    pub(crate) fn with_existing(self, existing: Option<BTreeSet<String>>) -> Self {
        Self { existing, ..self }
    }

    /// The decisions, by raw column.
    pub(crate) fn decisions(&self) -> &BTreeMap<String, PiiDecision> {
        &self.decisions
    }

    /// The raw columns raw has, `None` before the table's first load.
    pub(crate) fn existing(&self) -> Option<&BTreeSet<String>> {
        self.existing.as_ref()
    }

    /// Whether the raw column `name`, which raw does not have and no decision names, is
    /// flagged by its name, and so never read (MG-REQ-0406.1); a flagged one is remembered.
    pub(crate) fn held_by_name(&self, name: &str) -> bool {
        let known = self
            .existing
            .as_ref()
            .is_some_and(|existing| existing.contains(name));
        let held = !known && !self.decisions.contains_key(name) && detect_name(name).is_some();
        let mut named = self.named.borrow_mut();
        if held && !named.iter().any(|column| column == name) {
            named.push(name.to_owned());
        }
        held
    }

    /// The new raw columns flagged by their name so far, in the order they were found.
    pub(crate) fn named(&self) -> Vec<String> {
        self.named.borrow().clone()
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

    /// Whether the raw column `name` is decided `allow` and the key is that of a `dev-*`
    /// environment, which masks it (MG-REQ-1205.3).
    pub(crate) fn masks(&self, name: &str) -> bool {
        self.decisions.get(name) == Some(&PiiDecision::Allow) && self.key.is_some_and(PiiKey::masks)
    }

    /// `batch`, whose columns are named by their raw names, with each column of `masked`
    /// masked by its type in `types`, the raw types (MG-REQ-1205.3).
    pub(crate) fn masked<'m>(
        &self,
        batch: &RecordBatch,
        masked: impl Iterator<Item = &'m String> + Clone,
        types: &RawTypes,
    ) -> Result<RecordBatch, ArrowError> {
        let mut fields = Vec::new();
        let mut arrays: Vec<ArrayRef> = Vec::new();
        for (field, column) in batch.schema().fields().iter().zip(batch.columns()) {
            let known = types.iter().find(|(raw, _)| raw == field.name());
            let (Some((_, data_type)), Some(key), true) = (
                known,
                self.key,
                masked.clone().any(|raw| raw == field.name()),
            ) else {
                fields.push(Arc::clone(field));
                arrays.push(Arc::clone(column));
                continue;
            };
            let column = Mask::of(data_type).apply(key, column)?;
            let data_type = column.data_type().clone();
            fields.push(Arc::new(Field::new(field.name(), data_type, true)));
            arrays.push(column);
        }
        RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)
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
