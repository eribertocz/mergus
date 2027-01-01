//! What the SQL of a model without a declaration says: the tables that it names and the columns
//! that it gives (MG-REQ-0609.1).

use std::collections::{BTreeMap, BTreeSet};

use mergus_ports::{Database, PortError, ResultColumn, SqlParser};
use mergus_project::{
    CodeFile, Declaration, Fault, LayoutError, Query, describe_reading, read_names,
};

use super::same;

/// The tables that the SQL of a model names, each by the name that it is written with first.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct NamedTables(Query);

impl NamedTables {
    /// The names, in order.
    pub(super) fn names(&self) -> impl Iterator<Item = &String> {
        self.0.names.keys()
    }

    /// Whether only its data say which columns it gives.
    pub(super) fn is_shaped_by_data(&self) -> bool {
        self.0.shaped_by_data
    }
}

/// The tables that the SQL of `file` names, parsed by `parser`, or every rule that it breaks whatever
/// its inputs are. `declarations` are those of the project.
///
/// # Errors
///
/// Fails when the parser cannot be reached.
pub(super) fn named_tables(
    file: &CodeFile,
    declarations: &[Declaration],
    parser: &dyn SqlParser,
) -> Result<Result<NamedTables, Vec<Fault>>, LayoutError> {
    Ok(read_names(file, declarations, parser)?.map(NamedTables))
}

/// The tables of `known` that the name `local` of the code can be: those with that name, whatever
/// their schema is, but `own`, the table that the code makes.
pub(super) fn tables_called(
    local: &str,
    own: &str,
    known: impl IntoIterator<Item = String>,
) -> BTreeSet<String> {
    let last = |name: &str| name.rsplit('.').next().unwrap_or(name).to_owned();
    let known = known.into_iter();
    known
        .filter(|name| same(&last(name), local) && !same(name, own))
        .collect()
}

/// The columns that the SQL of `file` gives, whose names `named` are those of the tables `tables`,
/// prepared without data; or the rule that it breaks.
///
/// # Errors
///
/// Fails when the database does.
pub(super) fn draft_columns(
    database: &dyn Database,
    (file, named): (&CodeFile, &NamedTables),
    tables: &BTreeMap<String, &Declaration>,
) -> Result<Result<Vec<ResultColumn>, Fault>, PortError> {
    let read = named.0.names.iter().filter_map(|(local, names)| {
        let table = *tables.get(local)?;
        Some(names.iter().map(move |name| (name.as_str(), table)))
    });
    describe_reading(database, file, read.flatten())
}
