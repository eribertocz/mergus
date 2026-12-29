//! The raw names of the columns of a database table (MG-REQ-0408): a column equal to an
//! earlier one but for letter case is numbered as MG-REQ-0455.3 numbers the names of a file,
//! read by its exact quoted name under its raw name, and the name it holds is recorded in
//! `mergus.raw_columns` with the load's `mergus.loads` row (MG-REQ-0455.4).

use std::collections::BTreeMap;

use arrow::array::RecordBatch;
use mergus_source::{IncrementalReader, RawColumn, RawNames, Renumbered};

use crate::raw_rows::METADATA;

/// The names a load gives: the raw columns it adds, each with the name it holds, and the
/// report lines of the names it numbered.
#[derive(Clone, Debug, Default)]
pub(crate) struct Named {
    /// The raw columns the load adds: its rows of `mergus.raw_columns`.
    pub(crate) given: Vec<RawColumn>,
    /// The names stored under another raw name.
    pub(crate) renumbered: Vec<Renumbered>,
    /// Each raw name that is not the source's, with the source's.
    pub(crate) renamed: BTreeMap<String, String>,
}

/// Gives each column `reader` reads, but those `skipped`, its raw name: the raw columns of
/// `current` hold the name `held` records, else their own; the columns are taken in the order
/// the source describes them, a name taken by an earlier one but for letter case getting
/// `<name>_<n>`. The reader then reads each column under its raw name.
pub(crate) fn name_columns(
    reader: &mut IncrementalReader<'_>,
    table: &str,
    (current, held): (Option<&RecordBatch>, &BTreeMap<String, String>),
    skipped: &[String],
) -> Named {
    let existing = current
        .map(|rows| {
            rows.schema()
                .fields()
                .iter()
                .map(|field| field.name().clone())
                .filter(|raw| !METADATA.contains(&raw.as_str()))
                .map(|raw| RawColumn {
                    name: held.get(&raw).cloned().unwrap_or_else(|| raw.clone()),
                    raw,
                })
                .collect()
        })
        .unwrap_or_default();
    let mut names = RawNames::new(existing, &[]);
    let read: Vec<String> = reader
        .columns()
        .iter()
        .map(|column| column.name.clone())
        .filter(|name| !skipped.contains(name))
        .collect();
    let mut pairs = Vec::with_capacity(read.len());
    for (name, assigned) in read
        .iter()
        .zip(names.assign(table, &read, &BTreeMap::new()))
    {
        pairs.push((name.clone(), assigned.column.raw.clone()));
        names.keep(assigned);
    }
    reader.name_columns(&pairs);
    Named {
        renamed: pairs
            .into_iter()
            .filter(|(name, raw)| name != raw)
            .map(|(name, raw)| (raw, name))
            .collect(),
        given: names.given().to_vec(),
        renumbered: names.renumbered().to_vec(),
    }
}
