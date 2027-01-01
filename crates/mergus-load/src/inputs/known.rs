//! What Mergus knows of each loaded table, for the draft of its declaration (MG-REQ-0609.4): its
//! columns as the store holds them, or as their source gives them when it is read in place, its key
//! and which columns are of persons.

use std::collections::BTreeSet;

use mergus_ports::{Database, ResultColumn};
use mergus_project::{CHANGES, comparable};
use mergus_security::{PiiDecisions, PiiLabel};
use mergus_source::SourceCare;

use super::described::{described, raw_columns};
use super::planned::{Item, chosen};
use super::{Attach, InputError, Loadable};
use crate::SqlCatalog;
use crate::raw_rows::METADATA;
use crate::store_open::raw_failure;

/// What is known of a loaded table, with the names that raw has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownTable {
    /// Its name, `raw.<table>`.
    pub name: String,
    /// Its columns, in order, without those that Mergus adds to raw unless it is the table of the
    /// changes of another.
    pub columns: Vec<ResultColumn>,
    /// The columns of its key; none for a table of changes, where a row that changes is more than
    /// once.
    pub key: Vec<String>,
    /// The columns whose connection says that they hold data of persons.
    pub personal: Vec<String>,
}

/// What is known of each of `tables`, lowercase names `raw.<table>`: those of `store`, `None` when it
/// was never written, and those of a source with `raw = false` as `attach` finds them in
/// `environment`. A table that was never loaded is left out.
///
/// # Errors
///
/// Fails with [`InputError::Source`] when a source cannot be attached or described, or raw cannot
/// be read.
pub fn known_tables(
    (database, store): (&dyn Database, Option<&SqlCatalog>),
    project: Loadable<'_>,
    tables: &BTreeSet<String>,
    environment: &str,
    attach: &mut Attach<'_>,
) -> Result<Vec<KnownTable>, InputError> {
    let mut all = Vec::new();
    for item in chosen(project.configuration, project.seeds, Some(tables)) {
        if let Item::Table { source, table, .. } = &item
            && item.is_raw_off()
        {
            let care = SourceCare::of(source, environment);
            let mut attached = attach(source, &care).map_err(InputError::Source)?;
            let columns = described(&mut attached, table, &item.table())?;
            all.push(known(&item, &table.raw().current, columns));
            continue;
        }
        let Some(store) = store else { continue };
        let named = item.declared().raw();
        for name in [named.current, named.changes] {
            let lower = name.to_lowercase();
            if !tables.contains(&lower) {
                continue;
            }
            let found = raw_columns(database, store, std::slice::from_ref(&lower));
            let mut found = found.map_err(|error| InputError::Source(raw_failure(&error)))?;
            if let Some(columns) = found.remove(&lower) {
                all.push(known(&item, &name, columns));
            }
        }
    }
    Ok(all)
}

/// What is known of `item`, read as `name`, whose columns are `columns`.
fn known(item: &Item<'_>, name: &str, mut columns: Vec<ResultColumn>) -> KnownTable {
    let table = item.declared();
    let personal = match item {
        Item::Table { source, .. } => {
            let decisions = PiiDecisions::of(source).table(&table.name);
            let personal = decisions.into_iter();
            let personal = personal.filter(|(_, it)| it.label() == Some(PiiLabel::Pii));
            personal.map(|(column, _)| column).collect()
        }
        Item::Seed(_) => Vec::new(),
    };
    let is_of_changes = comparable(name).ends_with(CHANGES);
    if !is_of_changes {
        let is_added = |name: &str| METADATA.iter().any(|it| comparable(it) == comparable(name));
        columns.retain(|column| !is_added(&column.name));
    }
    KnownTable {
        name: name.to_owned(),
        columns,
        key: if is_of_changes {
            Vec::new()
        } else {
            table.key.clone()
        },
        personal,
    }
}
