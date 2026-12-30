//! What DuckDB says of the SQL of a model before it runs (MG-REQ-0604): it prepares each text
//! against empty tables with the declared columns of its inputs, so that no data is read.

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::text;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, PortError, ResultColumn, SessionLock, SqlText,
    quote_identifier, sql,
};

use super::fault::{Fault, Rule};
use super::result::check_result;
use super::{Declaration, Query, comparable};
use crate::sql::{model_sql, type_sql};

/// What is wrong in the SQL of each of `models`, a declaration with its query: that DuckDB cannot
/// prepare it, or that it does not give the declared columns. A query whose columns only its data
/// say is checked when it runs. `declarations` are those of the project.
///
/// # Errors
///
/// Fails when the database does.
pub fn prepare_queries<'a>(
    database: &dyn Database,
    models: impl IntoIterator<Item = (&'a Declaration, &'a Query)>,
    declarations: &[Declaration],
) -> Result<Vec<Fault>, PortError> {
    let mut session: Option<Box<dyn DatabaseConnection>> = None;
    let tables = declarations.iter().map(|it| (it.name.as_str(), it));
    let tables: BTreeMap<&str, &Declaration> = tables.collect();
    let mut made = Made::new();
    let mut faults = Vec::new();
    for (declaration, query) in models {
        if query.shaped_by_data {
            continue;
        }
        let session = match &mut session {
            Some(session) => session.as_mut(),
            None => session.insert(locked(database)?).as_mut(),
        };
        read_by(session, (declaration, query), &tables, &mut made)?;
        faults.extend(described(session, declaration)?);
    }
    Ok(faults)
}

/// A session that reads nothing.
fn locked(database: &dyn Database) -> Result<Box<dyn DatabaseConnection>, PortError> {
    let mut session = database.connect(&DatabaseLocation::InMemory)?;
    session.lock(&SessionLock::default())?;
    Ok(session)
}

/// The columns of the result of the query `code`, which reads the tables `tables`, each by its
/// name, prepared without data.
///
/// # Errors
///
/// Fails with [`PortError::Refused`] when DuckDB cannot prepare it.
pub fn describe_query<'a>(
    database: &dyn Database,
    code: &str,
    tables: impl IntoIterator<Item = (&'a str, &'a [ResultColumn])>,
) -> Result<Vec<ResultColumn>, PortError> {
    let mut session = locked(database)?;
    for (name, columns) in tables {
        session.create_empty_table(None, name, columns)?;
    }
    session.describe(&alone(code), &[])
}

/// The SQL of `declaration` as its columns are described, before [`declared_result`] takes them.
///
/// [`declared_result`]: super::declared_result
#[must_use]
pub fn code_alone(declaration: &Declaration) -> SqlText {
    let code = declaration.code_of(super::DUCKDB);
    alone(code.map_or("", |code| code.file.text.as_str()))
}

/// The query `code` in parentheses, on a line of its own, so that DuckDB counts the columns of its
/// first line right.
fn alone(code: &str) -> SqlText {
    let query = model_sql(code);
    sql!("(\n{query}\n)", query)
}

/// The empty tables of a session by their names as names are compared, each with the table whose
/// columns it has and how its name was written.
type Made<'a> = BTreeMap<String, (&'a str, BTreeSet<String>)>;

/// Makes an empty table for each name that `query`, that of `declaration`, reads an input by.
/// `made` are those of the session: the next model that reads the same one of `tables` by the same
/// name uses it again.
fn read_by<'a>(
    session: &mut dyn DatabaseConnection,
    (declaration, query): (&Declaration, &Query),
    tables: &BTreeMap<&'a str, &'a Declaration>,
    made: &mut Made<'a>,
) -> Result<(), PortError> {
    for input in &declaration.inputs {
        let (Some(names), Some(table)) = (
            query.names.get(&input.local),
            tables.get(input.table.as_str()),
        ) else {
            continue;
        };
        let columns = table.columns.iter().map(|column| {
            let name = quote_identifier(&column.name);
            let data_type = type_sql(&column.data_type);
            sql!("{name} {data_type}", name, data_type)
        });
        let columns = SqlText::join(columns, &sql!(", "));
        for name in names {
            // Two names that are one here may be one for DuckDB or not.
            let (of, written) = made.entry(comparable(name)).or_default();
            if *of != table.name {
                (*of, *written) = (&table.name, BTreeSet::new());
            }
            if !written.insert(name.clone()) {
                continue;
            }
            let name = quote_identifier(name);
            let create = sql!("CREATE OR REPLACE TABLE {name} ({columns})", name, columns);
            session.execute(&create, &[])?;
        }
    }
    Ok(())
}

/// What is wrong in the SQL of `declaration`, whose inputs are in `session`.
fn described(
    session: &mut dyn DatabaseConnection,
    declaration: &Declaration,
) -> Result<Vec<Fault>, PortError> {
    let Some(code) = declaration.code_of(super::DUCKDB) else {
        return Ok(Vec::new());
    };
    match session.describe(&alone(&code.file.text), &[]) {
        Ok(columns) => Ok(check_result(declaration, &columns)),
        // The query starts at the second line of what DuckDB prepares.
        Err(PortError::Refused { said, line }) => {
            let line = line.and_then(|line| line.checked_sub(1));
            Ok(vec![Fault {
                rule: Rule::T202,
                path: code.file.path.clone(),
                line,
                column: None,
                detail: text!("project-pauta-refused", error = said),
            }])
        }
        Err(error) => Err(error),
    }
}
