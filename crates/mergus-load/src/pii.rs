//! The PII decisions of a table, applied to its rows between reading the source and writing
//! raw, from the first load (MG-REQ-1031, MG-REQ-1033).

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use mergus_ports::ResultColumn;
use mergus_project::Source;
use mergus_security::{PiiDecision, PiiDecisions, PiiKey};
use mergus_source::{Chunk, ColumnChange, SchemaChange, SourceColumn};

use crate::file_rows::duckdb_type;
use crate::load_error::LoadError;
use crate::mask::Mask;
use crate::raw_rows::METADATA;

/// The decisions of one table, with the key of its pseudonyms.
pub(crate) struct TablePii<'a> {
    source_name: String,
    table: String,
    decisions: BTreeMap<String, PiiDecision>,
    key: Option<&'a PiiKey>,
    /// The mask of each `allow` column in a `dev-*` environment, by its name in the source.
    masks: BTreeMap<String, Mask>,
    /// The name in the source of each column raw holds under another name (MG-REQ-0408).
    renamed: BTreeMap<String, String>,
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
            masks: BTreeMap::new(),
            renamed: BTreeMap::new(),
        })
    }

    /// Takes the DuckDB types of `columns`, those of the source, which say how each `allow`
    /// column is masked when the key is that of a `dev-*` environment (MG-REQ-1205.3).
    pub(crate) fn mask(&mut self, columns: &[SourceColumn]) {
        if self.key.is_some_and(PiiKey::masks) {
            self.masks = columns
                .iter()
                .filter(|column| self.decisions.get(&column.name) == Some(&PiiDecision::Allow))
                .map(|column| (column.name.clone(), Mask::of(&column.data_type)))
                .collect();
        }
    }

    /// Takes the columns raw holds under another name: each raw name, then the source's.
    pub(crate) fn rename(&mut self, renamed: BTreeMap<String, String>) {
        self.renamed = renamed;
    }

    /// The decisions, by column.
    pub(crate) fn decisions(&self) -> &BTreeMap<String, PiiDecision> {
        &self.decisions
    }

    /// The columns not read: those decided `block`.
    pub(crate) fn blocked(&self) -> Vec<String> {
        self.decided(|decision| decision == PiiDecision::Block)
    }

    /// The columns read as text: those to be pseudonymized, and the integers to be masked, of
    /// any size.
    pub(crate) fn as_text(&self) -> Vec<String> {
        let mut columns = self.decided(|decision| matches!(decision, PiiDecision::Pseudonymize(_)));
        let integers = self
            .masks
            .iter()
            .filter(|(_, mask)| **mask == Mask::Integer);
        columns.extend(integers.map(|(column, _)| column.clone()));
        columns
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
                    old_type: duckdb_type(field.data_type())
                        .map_or_else(|| field.data_type().to_string(), String::from),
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

    /// `chunk` with its blocked columns dropped, and its pseudonymized and masked ones
    /// replaced.
    pub(crate) fn chunk(&self, chunk: Chunk) -> Result<Chunk, ArrowError> {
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

    /// `batch` with its blocked columns dropped, each pseudonymized column, read as DuckDB's
    /// `VARCHAR`, replaced by the pseudonyms of its values (MG-REQ-1033), and in a `dev-*`
    /// environment each `allow` one masked (MG-REQ-1205.3).
    fn batch(&self, batch: &RecordBatch) -> Result<RecordBatch, ArrowError> {
        let mut fields = Vec::new();
        let mut columns: Vec<ArrayRef> = Vec::new();
        for (field, column) in batch.schema().fields().iter().zip(batch.columns()) {
            let name = self.renamed.get(field.name()).unwrap_or(field.name());
            match self.decisions.get(name) {
                Some(PiiDecision::Allow) if let Some(key) = self.key.filter(|key| key.masks()) => {
                    // A column of no known type is NULL, never passed unmasked.
                    let mask = self.masks.get(name).copied().unwrap_or(Mask::Null);
                    let masked = mask.apply(key, column)?;
                    fields.push(Arc::new(Field::new(
                        field.name(),
                        masked.data_type().clone(),
                        true,
                    )));
                    columns.push(masked);
                }
                Some(PiiDecision::Block) => {}
                Some(PiiDecision::Pseudonymize(form)) => {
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
}

/// The columns of a raw table of `table` of `source`, as the source gives `columns`: without
/// its blocked columns, its pseudonymized ones as `VARCHAR` (MG-REQ-1031.3) and, when `key` is
/// that of a `dev-*` environment, its `allow` ones as they are masked (MG-REQ-1205.3).
pub(crate) fn raw_columns(
    source: &Source,
    table: &str,
    columns: Vec<ResultColumn>,
    key: Option<&PiiKey>,
) -> Vec<ResultColumn> {
    let masks = key.is_some_and(PiiKey::masks);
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
            Some(PiiDecision::Allow) if masks => Some(ResultColumn {
                data_type: Mask::raw_type(&column.data_type),
                name: column.name,
            }),
            _ => Some(column),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mergus_project::ConfigFile;
    use mergus_security::SecretString;

    use super::*;

    /// A source whose table `sales` has `decision` for its column `floor`.
    fn source(decision: serde_json::Value) -> Source {
        let mut value = serde_json::json!({ "kind": "database", "tables": { "sales": {} } });
        value["pii"]["sales.floor"] = decision;
        Source {
            name: "erp".to_owned(),
            file: ConfigFile {
                path: "code/sources/erp.toml".to_owned(),
                canonical: value.to_string(),
                value,
            },
        }
    }

    fn secret() -> SecretString {
        SecretString::from("0123456789abcdef0123456789abcdef")
    }

    /// The decision of a column holds also when raw has it under another name (MG-REQ-0408).
    #[test]
    fn mg_req_1031_a_renamed_column_keeps_its_decision() {
        let source = source("pseudonymize".into());
        let key = PiiKey::new(secret()).unwrap();
        let mut pii = TablePii::of(&source, "sales", Some(&key)).unwrap();
        pii.rename([("floor_2".to_owned(), "floor".to_owned())].into());
        let text: ArrayRef = Arc::new(StringArray::from(vec!["first"]));
        let names = [("floor_2", text.clone()), ("other", text)];
        let batch = RecordBatch::try_from_iter(names).unwrap();
        let masked = pii.batch(&batch).unwrap();
        let value = |column: usize| masked.column(column).as_string::<i32>().value(0).to_owned();
        assert_eq!(Some(value(0)), key.pseudonym(None, Some("first")));
        assert_eq!(value(1), "first");
    }

    /// MG-REQ-1205.3: a model is described with the type raw holds an `allow` column in: any
    /// integer is a `BIGINT` where the key masks, and keeps its type everywhere else.
    #[test]
    fn mg_req_1205_3_an_allowed_integer_is_described_as_raw_holds_it() {
        let source = source(serde_json::json!({ "allow": true, "reason": "needed" }));
        let types = |key: Option<PiiKey>| {
            let columns = ["floor", "size"].map(|name| ResultColumn {
                name: name.to_owned(),
                data_type: "SMALLINT".to_owned(),
            });
            let found = raw_columns(&source, "sales", columns.to_vec(), key.as_ref());
            found
                .into_iter()
                .map(|column| column.data_type)
                .collect::<Vec<_>>()
        };
        let dev = PiiKey::dev(secret()).unwrap();
        assert_eq!(types(Some(dev)), ["BIGINT", "SMALLINT"]);
        let prod = PiiKey::new(secret()).unwrap();
        for key in [Some(prod), None] {
            assert_eq!(types(key), ["SMALLINT", "SMALLINT"]);
        }
    }
}
