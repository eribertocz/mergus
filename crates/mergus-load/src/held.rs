//! The PII detector applied to the columns a load adds to raw (MG-REQ-0406, MG-REQ-1031.2):
//! a column raw does not have yet, with no `[pii]` decision, is checked by its name, then by
//! a sample of its first values; a flagged one never reaches raw and is reported as an
//! `MG-1008` warning, one that passes as a notice, except at a table's first load.

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::{BTreeMap, BTreeSet};

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::{can_cast_types, cast};
use arrow::datatypes::DataType;
use arrow::error::ArrowError;
use mergus_security::{PiiDecision, PiiKind, detect_name, detect_sample};
use mergus_source::{DeclaredTable, DeletePolicy};

use crate::raw_rows::offset_zone;

/// The values of a column the detector samples (MG-REQ-0406.1).
pub(crate) const SAMPLE: usize = 100;

/// A column held because it looks personal: not loaded until it is classified, an `MG-1008`
/// warning that never changes the exit code (MG-REQ-0406.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldColumn {
    /// The source.
    pub source_name: String,
    /// The declared table.
    pub table: String,
    /// The column, by the name a `[pii]` key gives it.
    pub column: String,
    /// What the detector found: `email`, `phone`, `document`, `iban`, `card`, `name` or
    /// `address`.
    pub kind: &'static str,
}

impl HeldColumn {
    /// The `MG-####` code of the warning (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-1008"
    }
}

impl Told for HeldColumn {
    fn text(&self) -> Text {
        text!(
            "load-held-column",
            source_name = &self.source_name,
            table = &self.table,
            column = &self.column,
            kind = self.kind
        )
    }
}

displayed!(HeldColumn);

/// A new column that passed the detector: a line of the run report (MG-REQ-0406.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassedColumn {
    /// The source.
    pub source_name: String,
    /// The declared table.
    pub table: String,
    /// The column.
    pub column: String,
}

impl Told for PassedColumn {
    fn text(&self) -> Text {
        text!(
            "load-passed-column",
            source_name = &self.source_name,
            table = &self.table,
            column = &self.column
        )
    }
}

displayed!(PassedColumn);

/// A flagged column a table cannot load without: its `key`, its `incremental` column or its
/// `deletes = { column = "<name>" }` column. It is not held: the table stops before anything of it
/// is written, `MG-1009`, exit code 1, and the other tables load (MG-REQ-0406.6).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct RequiredColumn {
    /// The source.
    pub source_name: String,
    /// The declared table.
    pub table: String,
    /// The column.
    pub column: String,
    /// What the detector found.
    pub kind: &'static str,
    /// What Mergus uses it for: `key`, `incremental column` or `deletes column`.
    pub role: Text,
}

impl RequiredColumn {
    /// The `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-1009"
    }
}

impl Told for RequiredColumn {
    fn text(&self) -> Text {
        text!(
            "load-required-column",
            source_name = &self.source_name,
            table = &self.table,
            column = &self.column,
            kind = &self.kind,
            role = &self.role
        )
    }
}

displayed!(RequiredColumn);

/// What the PII detector reported of the extractions: the lines of the run report
/// (MG-REQ-0406.2, MG-REQ-0406.3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detected {
    /// The columns held, each an `MG-1008` warning, in the order they were found.
    pub held: Vec<HeldColumn>,
    /// The new columns that passed; none at a table's first load.
    pub passed: Vec<PassedColumn>,
}

/// The detector of one load of one table.
#[derive(Debug, Default)]
pub(crate) struct Detector {
    source_name: String,
    table: String,
    /// Whether raw has no column of the table yet.
    first: bool,
    /// Every column checked, in order, with what the detector found; `None` while its sample
    /// is taken, `Some(None)` once it passed.
    checked: Vec<(String, Option<Option<PiiKind>>)>,
    /// The sample of each column whose name does not flag it.
    samples: BTreeMap<String, Vec<String>>,
    /// The columns the table cannot load without, each with its role (MG-REQ-0406.6).
    required: Vec<(String, Text)>,
}

impl Detector {
    /// The detector of `table` of `source_name`, whose columns are `columns`: those `existing`
    /// in raw and those `decided` are not checked; the others are checked by name now
    /// (MG-REQ-0406.1). `existing` is `None` when raw has no column of the table yet.
    pub(crate) fn new(
        (source_name, table): (&str, &str),
        columns: impl IntoIterator<Item = String>,
        existing: Option<&BTreeSet<String>>,
        decided: &BTreeMap<String, PiiDecision>,
    ) -> Self {
        let mut detector = Self {
            source_name: source_name.to_owned(),
            table: table.to_owned(),
            first: existing.is_none(),
            ..Self::default()
        };
        for column in columns {
            let known = existing.is_some_and(|existing| existing.contains(&column));
            if known || decided.contains_key(&column) || detector.has(&column) {
                continue;
            }
            match detect_name(&column) {
                Some(kind) => detector.checked.push((column, Some(Some(kind)))),
                None => {
                    detector.samples.insert(column.clone(), Vec::new());
                    detector.checked.push((column, None));
                }
            }
        }
        detector
    }

    /// The detector, knowing the columns the table cannot load without, each with its role:
    /// `key`, `incremental column` or `deletes column` (MG-REQ-0406.6).
    pub(crate) fn requiring(self, required: Vec<(String, Text)>) -> Self {
        Self { required, ..self }
    }

    /// The error of the first column the table cannot load without that the detector
    /// flagged, by its name or, once decided, by its sample (MG-REQ-0406.6).
    pub(crate) fn required_flagged(&self) -> Option<RequiredColumn> {
        self.checked.iter().find_map(|(column, found)| {
            let kind = (*found)??;
            let (_, role) = self.required.iter().find(|(name, _)| name == column)?;
            Some(RequiredColumn {
                source_name: self.source_name.clone(),
                table: self.table.clone(),
                column: column.clone(),
                kind: kind_name(kind),
                role: role.clone(),
            })
        })
    }

    fn has(&self, column: &str) -> bool {
        self.checked.iter().any(|(name, _)| name == column)
    }

    /// The columns flagged by their name, never read.
    pub(crate) fn named(&self) -> Vec<String> {
        self.checked
            .iter()
            .filter(|(column, found)| {
                matches!(found, Some(Some(_))) && !self.samples.contains_key(column)
            })
            .map(|(column, _)| column.clone())
            .collect()
    }

    /// The columns that must not reach raw (MG-REQ-0146): those it flagged, and those still
    /// waiting for their sample.
    pub(crate) fn unclassified(&self) -> Vec<String> {
        self.checked
            .iter()
            .filter(|(_, found)| !matches!(found, Some(None)))
            .map(|(column, _)| column.clone())
            .collect()
    }

    /// The source and the table of the detector.
    pub(crate) fn table(&self) -> (&str, &str) {
        (&self.source_name, &self.table)
    }

    /// Whether a column still waits for its sample.
    pub(crate) fn waiting(&self) -> bool {
        self.checked.iter().any(|(_, found)| found.is_none())
    }

    /// Adds the non-null values of `batches` to the samples still short of [`SAMPLE`].
    ///
    /// # Errors
    ///
    /// Fails when a sampled column cannot be cast to text.
    pub(crate) fn observe<'b>(
        &mut self,
        batches: impl IntoIterator<Item = &'b RecordBatch>,
    ) -> Result<(), ArrowError> {
        for batch in batches {
            for (column, sample) in &mut self.samples {
                // A nested value (`STRUCT`, `LIST`) has no text to match a pattern.
                let Some(values) = batch
                    .column_by_name(column)
                    .filter(|values| can_cast_types(values.data_type(), &DataType::Utf8))
                else {
                    continue;
                };
                let text = cast(&offset_zone(values)?, &DataType::Utf8)?;
                let text = text.as_string::<i32>();
                let left = SAMPLE.saturating_sub(sample.len());
                sample.extend(
                    (0..text.len())
                        .filter(|row| !text.is_null(*row))
                        .take(left)
                        .map(|row| text.value(row).to_owned()),
                );
            }
        }
        Ok(())
    }

    /// Whether every sample holds [`SAMPLE`] values.
    pub(crate) fn complete(&self) -> bool {
        self.checked
            .iter()
            .filter(|(_, found)| found.is_none())
            .all(|(column, _)| self.samples.get(column).is_some_and(|s| s.len() >= SAMPLE))
    }

    /// Decides each column still waiting by its sample, which is then dropped; an empty
    /// sample passes (MG-REQ-0406.1).
    pub(crate) fn decide(&mut self) {
        for (column, found) in &mut self.checked {
            if found.is_none() {
                let sample = self
                    .samples
                    .get(column.as_str())
                    .cloned()
                    .unwrap_or_default();
                let values: Vec<&str> = sample.iter().map(String::as_str).collect();
                *found = Some(detect_sample(&values));
            }
        }
        for sample in self.samples.values_mut() {
            sample.clear();
            sample.shrink_to_fit();
        }
    }

    /// What it decided of each column it checked: the kind of one it flagged, `None` for one that
    /// passed.
    pub(crate) fn decided(&self) -> Vec<(String, Option<String>)> {
        let name = |kind: &Option<PiiKind>| kind.map(|kind| kind_name(kind).to_owned());
        self.checked
            .iter()
            .filter_map(|(column, found)| Some((column.clone(), name(found.as_ref()?))))
            .collect()
    }

    /// Takes what the beginning of an interrupted load `decided` of the columns that wait for
    /// their sample: the rows it kept have those that passed and no other (MG-REQ-0406.1).
    pub(crate) fn resume(&mut self, decided: &[(String, Option<String>)]) {
        for (column, found) in &mut self.checked {
            if found.is_none()
                && let Some((_, kind)) = decided.iter().find(|(name, _)| name == column)
            {
                *found = Some(kind.as_deref().and_then(kind_of));
            }
        }
    }

    /// The columns flagged by their sample, removed from every batch before it is written.
    pub(crate) fn sampled(&self) -> Vec<String> {
        self.checked
            .iter()
            .filter(|(column, found)| {
                matches!(found, Some(Some(_))) && self.samples.contains_key(column)
            })
            .map(|(column, _)| column.clone())
            .collect()
    }

    /// `batch` without the columns its sample flagged.
    ///
    /// # Errors
    ///
    /// Fails when the batch cannot be rebuilt.
    pub(crate) fn strip(&self, batch: &RecordBatch) -> Result<RecordBatch, ArrowError> {
        let dropped = self.sampled();
        if dropped.is_empty() {
            return Ok(batch.clone());
        }
        let schema = batch.schema();
        let kept: Vec<usize> = (0..schema.fields().len())
            .filter(|index| !dropped.contains(schema.field(*index).name()))
            .collect();
        batch.project(&kept)
    }

    /// What the detector reports: each column held, and each that passed but at a table's
    /// first load (MG-REQ-0406.2, MG-REQ-0406.3). A column still waiting is decided first.
    pub(crate) fn report(mut self) -> Detected {
        self.decide();
        let mut detected = Detected::default();
        for (column, found) in self.checked {
            match found.flatten() {
                Some(kind) => detected.held.push(HeldColumn {
                    source_name: self.source_name.clone(),
                    table: self.table.clone(),
                    column,
                    kind: kind_name(kind),
                }),
                None if !self.first => detected.passed.push(PassedColumn {
                    source_name: self.source_name.clone(),
                    table: self.table.clone(),
                    column,
                }),
                None => {}
            }
        }
        detected
    }
}

/// The columns `table` cannot load without, each with its role: its key, its incremental
/// column and the column of `deletes` (MG-REQ-0406.6).
pub(crate) fn required(table: &DeclaredTable, deletes: &DeletePolicy) -> Vec<(String, Text)> {
    let key = table
        .key
        .iter()
        .map(|column| (column.clone(), text!("load-role-key")));
    let incremental = table
        .incremental
        .iter()
        .map(|column| (column.clone(), text!("load-role-incremental")));
    let deleted = match deletes {
        DeletePolicy::Column(column) => Some((column.clone(), text!("load-role-deletes"))),
        _ => None,
    };
    key.chain(incremental).chain(deleted).collect()
}

/// The kinds of the detector.
const KINDS: [PiiKind; 7] = [
    PiiKind::Email,
    PiiKind::Phone,
    PiiKind::Document,
    PiiKind::Iban,
    PiiKind::Card,
    PiiKind::Name,
    PiiKind::Address,
];

/// The kind whose name in the incident is `name`.
fn kind_of(name: &str) -> Option<PiiKind> {
    KINDS.into_iter().find(|kind| kind_name(*kind) == name)
}

/// The name of `kind` in the incident (MG-REQ-0406.2).
fn kind_name(kind: PiiKind) -> &'static str {
    match kind {
        PiiKind::Email => "email",
        PiiKind::Phone => "phone",
        PiiKind::Document => "document",
        PiiKind::Iban => "iban",
        PiiKind::Card => "card",
        PiiKind::Name => "name",
        PiiKind::Address => "address",
    }
}
