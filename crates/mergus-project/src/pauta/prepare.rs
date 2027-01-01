//! What DuckDB says of the SQL of a model before it runs (MG-REQ-0604): it prepares each text
//! against empty tables with the declared columns of its inputs, so that no data is read.

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::text;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, PortError, ResultColumn, SessionLock, SqlText,
    quote_identifier, sql,
};

use super::declaration::CodeFile;
use super::fault::{Fault, Rule};
use super::result::check_result;
use super::{Declaration, Query, comparable};
use crate::sql::{model_sql, type_sql};

/// How many queries DuckDB prepares in one statement: one alone takes nearly the time of fifty.
const TOGETHER: usize = 50;

/// What the names begin with that tell the queries of one statement apart. The local name of an
/// input never has it.
const APART: char = '\u{1}';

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
    let mut waiting: Vec<(&Declaration, &CodeFile)> = Vec::new();
    for (declaration, query) in models {
        let Some(code) = declaration.code_of(super::DUCKDB) else {
            continue;
        };
        if query.shaped_by_data {
            continue;
        }
        let session = match &mut session {
            Some(session) => session.as_mut(),
            None => session.insert(locked(database)?).as_mut(),
        };
        let read = read_by((declaration, query), &tables);
        // The queries that wait read the tables as they are.
        let taken = read.iter().any(|(name, table)| {
            let made = made.get(&comparable(name));
            made.is_some_and(|(of, _)| *of != table.name)
        });
        if taken || waiting.len() == TOGETHER {
            faults.extend(described(session, &waiting)?);
            waiting.clear();
        }
        for (name, table) in read {
            make(session, name, table, &mut made)?;
        }
        waiting.push((declaration, &code.file));
    }
    if let Some(session) = &mut session {
        faults.extend(described(session.as_mut(), &waiting)?);
    }
    Ok(faults)
}

/// What is wrong in the SQL of the checks of `declarations` that are queries: that DuckDB cannot
/// prepare it. `checks` are the ones to look at, each as [`Declaration::of_check`] gives it, with
/// its query. What they return is bad rows, whatever their columns are.
///
/// # Errors
///
/// Fails when the database does.
pub fn prepare_checks<'a>(
    database: &dyn Database,
    checks: impl IntoIterator<Item = (&'a Declaration, &'a Query)>,
) -> Result<Vec<Fault>, PortError> {
    let mut session: Option<Box<dyn DatabaseConnection>> = None;
    let mut made = Made::new();
    let mut faults = Vec::new();
    for (declaration, query) in checks {
        let Some(code) = declaration.code_of(super::DUCKDB) else {
            continue;
        };
        if query.shaped_by_data {
            continue;
        }
        let session = match &mut session {
            Some(session) => session.as_mut(),
            None => session.insert(locked(database)?).as_mut(),
        };
        for name in query.names.values().flatten() {
            make(session, name, declaration, &mut made)?;
        }
        faults.extend(described_alone(session, &code.file)?.err());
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

/// The columns of the result of the SQL of `file`, which reads each of `read`, a name with its table,
/// prepared without data; or why DuckDB refuses it.
///
/// # Errors
///
/// Fails when the database does.
pub fn describe_reading<'a>(
    database: &dyn Database,
    file: &CodeFile,
    read: impl IntoIterator<Item = (&'a str, &'a Declaration)>,
) -> Result<Result<Vec<ResultColumn>, Fault>, PortError> {
    let mut session = locked(database)?;
    let mut made = Made::new();
    for (name, table) in read {
        make(session.as_mut(), name, table, &mut made)?;
    }
    described_alone(session.as_mut(), file)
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

/// Each name that `query`, that of `declaration`, reads an input by, with its table of `tables`.
fn read_by<'q, 'a>(
    (declaration, query): (&Declaration, &'q Query),
    tables: &BTreeMap<&str, &'a Declaration>,
) -> Vec<(&'q str, &'a Declaration)> {
    let mut read = Vec::new();
    for input in &declaration.inputs {
        let (Some(names), Some(table)) = (
            query.names.get(&input.local),
            tables.get(input.table.as_str()),
        ) else {
            continue;
        };
        read.extend(names.iter().map(|name| (name.as_str(), *table)));
    }
    read
}

/// Makes an empty table with the columns of `table` and the name `name`. `made` are those of the
/// session: the next model that reads the same one by the same name uses it again.
fn make<'a>(
    session: &mut dyn DatabaseConnection,
    name: &str,
    table: &'a Declaration,
    made: &mut Made<'a>,
) -> Result<(), PortError> {
    // Two names that are one here may be one for DuckDB or not.
    let (of, written) = made.entry(comparable(name)).or_default();
    if *of != table.name {
        (*of, *written) = (&table.name, BTreeSet::new());
    }
    if !written.insert(name.to_owned()) {
        return Ok(());
    }
    let columns = table.columns.iter().map(|column| {
        let name = quote_identifier(&column.name);
        let data_type = type_sql(&column.data_type);
        sql!("{name} {data_type}", name, data_type)
    });
    let columns = SqlText::join(columns, &sql!(", "));
    let name = quote_identifier(name);
    let create = sql!("CREATE OR REPLACE TABLE {name} ({columns})", name, columns);
    session.execute(&create, &[]).map(|_| ())
}

/// What is wrong in the SQL of each of `models`, a declaration with its code, whose inputs are in
/// `session`. The ones that are right are found together; what is wrong in another one is what
/// DuckDB says of it alone.
fn described(
    session: &mut dyn DatabaseConnection,
    models: &[(&Declaration, &CodeFile)],
) -> Result<Vec<Fault>, PortError> {
    let given = match models {
        [] | [_] => None,
        _ => described_together(session, models)?,
    };
    let mut faults = Vec::new();
    for (at, (declaration, code)) in models.iter().enumerate() {
        let given = given.as_ref().and_then(|given| given.get(at));
        let right = |given: &Vec<_>| check_result(declaration, given).is_empty();
        if !given.is_some_and(right) || hides_a_column_twice(declaration) {
            match described_alone(session, code)? {
                Ok(given) => faults.extend(check_result(declaration, &given)),
                Err(fault) => faults.push(fault),
            }
        }
    }
    Ok(faults)
}

/// The columns that each of `models` gives, prepared in one statement; `None` when DuckDB
/// refuses one of them or their columns cannot be told apart. Each is a `WITH`, which sees no
/// column of another.
fn described_together(
    session: &mut dyn DatabaseConnection,
    models: &[(&Declaration, &CodeFile)],
) -> Result<Option<Vec<Vec<ResultColumn>>>, PortError> {
    let name = |at: usize| quote_identifier(&format!("{APART}{at}"));
    let queries = models.iter().enumerate().map(|(at, (_, code))| {
        let (name, query) = (name(at), alone(&code.text));
        sql!("{name} AS {query}", name, query)
    });
    let columns = (0..models.len()).map(|at| {
        let name = name(at);
        sql!("1 AS {name}, {name}.*", name)
    });
    let comma = sql!(", ");
    let queries = SqlText::join(queries, &comma);
    let columns = SqlText::join(columns, &comma);
    let names = SqlText::join((0..models.len()).map(name), &comma);
    let all = sql!(
        "WITH {queries} SELECT {columns} FROM {names}",
        queries,
        columns,
        names
    );
    let given = match session.describe(&all, &[]) {
        Ok(given) => given,
        Err(PortError::Refused { .. }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let parts = given.split(|column| column.name.starts_with(APART));
    // Nothing is before the first name.
    let parts: Vec<_> = parts.skip(1).map(<[_]>::to_vec).collect();
    Ok((parts.len() == models.len()).then_some(parts))
}

/// Whether `declaration` has a column with the name that DuckDB gives, in a `WITH`, to the second
/// column of the name of another: `day_1` next to `day`.
fn hides_a_column_twice(declaration: &Declaration) -> bool {
    let names = || declaration.columns.iter().map(|column| &column.name);
    names().any(|name| {
        name.rsplit_once('_').is_some_and(|(first, number)| {
            number.parse::<usize>().is_ok() && names().any(|name| name.eq_ignore_ascii_case(first))
        })
    })
}

/// The columns that `code` gives, whose inputs are in `session`, or why DuckDB refuses it.
fn described_alone(
    session: &mut dyn DatabaseConnection,
    code: &CodeFile,
) -> Result<Result<Vec<ResultColumn>, Fault>, PortError> {
    match session.describe(&alone(&code.text), &[]) {
        Ok(columns) => Ok(Ok(columns)),
        // The query starts at the second line of what DuckDB prepares.
        Err(PortError::Refused { said, line }) => {
            let line = line.and_then(|line| line.checked_sub(1));
            Ok(Err(Fault {
                rule: Rule::T202,
                path: code.path.clone(),
                line,
                column: None,
                detail: text!("project-pauta-refused", error = said),
            }))
        }
        Err(error) => Err(error),
    }
}
