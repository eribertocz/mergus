//! The rows section of `mergus diff`: the row count of each table whose physical table or
//! pin differs, and the sum of its numeric columns, each read at its pinned version
//! (MG-REQ-1221.5).

use mergus_contracts::{Text, Told, text};
use std::collections::BTreeSet;
use std::path::Path;

use arrow::array::{Array, Int64Array, StringArray};
use arrow::record_batch::RecordBatch;
use mergus_adapter_ducklake::{DuckLakeSession, qualified_table};
use mergus_contracts::generated::mergus_diff_v1::{Rows, Sum, TableRows};
use mergus_contracts::generated::mergus_manifest_v1::{PinKind, Table};
use mergus_contracts::names::catalog::{KIND, LOGICAL_TYPE, NAME, kind};
use mergus_load::store_of;
use mergus_ports::{DuckLakeAccess, SqlText, SqlValue, quote_identifier, sql};
use serde_json::Value;

use super::{Compared, DiffError, DiffPorts, unreadable};
use crate::change::columns;

/// The kinds of logical type whose columns are summed.
const NUMERIC: [&str; 3] = [kind::INTEGER, kind::DECIMAL, kind::FLOAT];

/// Each table whose physical table or pin differs between `older` and `newer`, or that only
/// one names, with its rows on each side that pins it at a DuckLake snapshot, sorted by name.
///
/// # Errors
///
/// Fails with [`DiffError::Unreadable`] when a gold cannot be attached or a pinned version
/// cannot be read.
pub(super) fn rows(
    ports: &DiffPorts<'_>,
    root: &Path,
    older: &Compared,
    newer: &Compared,
) -> Result<Vec<TableRows>, DiffError> {
    let pairs = differing(older, newer);
    let mut from = Reader::new(ports, root, older);
    let before = pairs
        .iter()
        .map(|(_, before, _, summed)| from.read(before.as_ref(), summed))
        .collect::<Result<Vec<_>, _>>()?;
    let mut to = Reader::new(ports, root, newer);
    let mut found = Vec::with_capacity(pairs.len());
    for ((table, _, after, summed), from) in pairs.into_iter().zip(before) {
        found.push(TableRows {
            from,
            to: to.read(after.as_ref(), &summed)?,
            table,
        });
    }
    Ok(found)
}

/// A table whose rows are compared: its name, its entry on each side, and the columns summed.
type Pair = (String, Option<Table>, Option<Table>, Vec<String>);

/// Each table whose physical table or pin differs between `older` and `newer`, or that only
/// one names, sorted by name.
fn differing(older: &Compared, newer: &Compared) -> Vec<Pair> {
    let entry = |compared: &Compared, name: &str| {
        compared
            .manifest
            .tables
            .iter()
            .find(|table| table.name == name)
            .cloned()
    };
    let names: BTreeSet<&String> = older
        .manifest
        .tables
        .iter()
        .chain(&newer.manifest.tables)
        .map(|table| &table.name)
        .collect();
    let mut pairs = Vec::new();
    for name in names {
        let (before, after) = (entry(older, name), entry(newer, name));
        if let (Some(before), Some(after)) = (&before, &after)
            && before.physical == after.physical
            && before.pin == after.pin
        {
            continue;
        }
        let summed = match (&before, &after) {
            (Some(before), Some(after)) => summed(older, newer, before, after),
            _ => Vec::new(),
        };
        pairs.push((name.clone(), before, after, summed));
    }
    pairs
}

/// The numeric columns of the table `before` in `older` and `after` in `newer` present on
/// both sides, with no PII label on either side (MG-REQ-1035), sorted.
fn summed(older: &Compared, newer: &Compared, before: &Table, after: &Table) -> Vec<String> {
    let numeric = |schema: &Value, table: &Table| -> BTreeSet<String> {
        columns(schema, &table.name)
            .into_iter()
            .filter(|column| {
                let kind = column
                    .get(LOGICAL_TYPE)
                    .and_then(|logical| logical.get(KIND));
                kind.and_then(Value::as_str)
                    .is_some_and(|kind| NUMERIC.contains(&kind))
            })
            .filter_map(|column| Some(column.get(NAME)?.as_str()?.to_owned()))
            .collect()
    };
    let labelled = |table: &Table| -> BTreeSet<String> {
        table
            .pii
            .iter()
            .flatten()
            .map(|column| column.column.clone())
            .collect()
    };
    let (labelled_before, labelled_after) = (labelled(before), labelled(after));
    numeric(&older.schema, before)
        .intersection(&numeric(&newer.schema, after))
        .filter(|column| !labelled_before.contains(*column) && !labelled_after.contains(*column))
        .cloned()
        .collect()
}

/// The store of one side, attached the first time a table of it is read.
struct Reader<'a> {
    ports: &'a DiffPorts<'a>,
    root: &'a Path,
    compared: &'a Compared,
    session: Option<DuckLakeSession>,
}

impl<'a> Reader<'a> {
    fn new(ports: &'a DiffPorts<'a>, root: &'a Path, compared: &'a Compared) -> Self {
        Self {
            ports,
            root,
            compared,
            session: None,
        }
    }

    /// The rows of `table` at its pinned snapshot, with the sums of `summed`; `None` when
    /// there is no table or it is not pinned at a DuckLake snapshot.
    fn read(
        &mut self,
        table: Option<&Table>,
        summed: &[String],
    ) -> Result<Option<Rows>, DiffError> {
        let Some(table) = table else {
            return Ok(None);
        };
        let (PinKind::DucklakeSnapshot, Some(snapshot)) = (table.pin.kind, &table.pin.snapshot_id)
        else {
            return Ok(None);
        };
        let environment = &self.compared.environment;
        let failed = |reason: Text| unreadable(environment, reason);
        let snapshot: i64 = snapshot.parse().map_err(|_| {
            failed(text!(
                "upkeep-diff-not-a-snapshot",
                snapshot,
                table = &table.name
            ))
        })?;
        let session = self.session()?;
        let mut selected = vec![sql!("count(*)")];
        selected.extend(
            summed
                .iter()
                .map(|column| quote_identifier(column))
                .map(|column| sql!("CAST(sum({column}) AS VARCHAR)", column)),
        );
        let target = qualified_table(session.alias(), &table.physical);
        let query = sql!(
            "SELECT {selected} FROM {target} AT (VERSION => ?)",
            target,
            selected = SqlText::join(selected, &sql!(", "))
        );
        let batches = session
            .connection()
            .query_arrow(&query, &[SqlValue::Integer(snapshot)])
            .map_err(|error| {
                failed(text!(
                    "upkeep-diff-of",
                    name = &table.name,
                    error = error.text::<Text, _>()
                ))
            })?;
        counted(&batches, summed)
            .map(Some)
            .ok_or_else(|| failed(text!("upkeep-diff-no-count", table = &table.name)))
    }

    /// The session where the store of this side is attached, only to read it.
    fn session(&mut self) -> Result<&DuckLakeSession, DiffError> {
        if self.session.is_none() {
            let compared = self.compared;
            let failed = |reason: Text| unreadable(&compared.environment, reason);
            let ports = self.ports;
            let store = store_of(
                &compared.configuration,
                self.root,
                ports.secrets,
                ports.files,
            )
            .map_err(|error| failed(error.text()))?;
            let access = DuckLakeAccess {
                read_only: true,
                snapshot: None,
            };
            let session = DuckLakeSession::open(ports.database, &store.catalog, &access)
                .map_err(|error| failed(error.text()))?;
            self.session = Some(session);
        }
        self.session.as_ref().ok_or_else(|| {
            unreadable(
                &self.compared.environment,
                text!("upkeep-diff-gold-not-attached"),
            )
        })
    }
}

/// The row count and the sums of `summed` in the one row of `batches`; `None` without a
/// count.
fn counted(batches: &[RecordBatch], summed: &[String]) -> Option<Rows> {
    let batch = batches.iter().find(|batch| batch.num_rows() > 0)?;
    let row_count = batch
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .filter(|counts| counts.is_valid(0))
        .map(|counts| counts.value(0))?;
    let sums = summed
        .iter()
        .enumerate()
        .map(|(index, column)| Sum {
            column: column.clone(),
            sum: batch
                .columns()
                .get(index + 1)
                .and_then(|sums| sums.as_any().downcast_ref::<StringArray>())
                .filter(|sums| sums.is_valid(0))
                .map(|sums| sums.value(0).to_owned()),
        })
        .collect();
    Some(Rows { row_count, sums })
}
