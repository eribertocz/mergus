//! A `.sql` model as a step: one query (MG-REQ-0601) whose parameters are bound
//! (MG-REQ-0603, MG-REQ-0694) and whose schema DuckDB gives against empty inputs (MG-REQ-0604).

use mergus_contracts::Text;
use std::collections::BTreeMap;

use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, PortError, ResultColumn, SessionLock,
    SqlParser, SqlText, SqlValue, sql,
};

use super::tree::Rewrite;
use super::{KnownTables, walk_sql};
use crate::{LayoutError, ProjectError};

/// The query of every row of `text`, the SQL of a step of a model, on lines of its own.
pub(super) fn every_row(text: &str) -> SqlText {
    let text = SqlText::external(text);
    sql!("SELECT * FROM (\n{text}\n)", text)
}

/// A `.sql` model that passed the checks of MG-REQ-0374 and MG-REQ-0603.
#[derive(Clone, Debug, PartialEq)]
pub struct SqlStep {
    /// The path of the model, relative to the project root.
    pub path: String,
    /// The text of the model, exactly as in its file.
    pub text: String,
    /// The statement Mergus sends: [`SqlStep::text`] with each parameter of type
    /// `TIMESTAMPTZ` read as `CAST($period_start AS TIMESTAMPTZ)`, so that DuckDB types it
    /// `TIMESTAMPTZ` from the bound instant (see [`SqlValue::TimestampTz`]), and each raw table
    /// or seed named without its schema as `raw.<table>` (MG-REQ-0676.1). Values are never
    /// written into it.
    pub sql: SqlText,
    /// The parameters the query names (`$run_date` is `run_date`), in the order DuckDB
    /// numbers them, which is the order [`SqlStep::bind`] gives their values in.
    pub parameters: Vec<String>,
    /// The text of each file of macros of the project, which the session that runs the step
    /// runs first (MG-REQ-0643).
    pub macros: Vec<String>,
    /// The value of each project parameter among them, by name.
    values: BTreeMap<String, SqlValue>,
}

/// The values of the run parameters, each of its fixed type (MG-REQ-0603). The default, all
/// zero, gives the typed placeholders of MG-REQ-0604.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunParameters {
    /// `$run_date`, a `DATE`: days since 1970-01-01.
    pub run_date: i32,
    /// `$run_time`, a `TIMESTAMP`: microseconds since 1970-01-01 00:00:00 UTC.
    pub run_time: i64,
    /// `$period_start`, a `TIMESTAMPTZ`: microseconds since 1970-01-01 00:00:00 UTC.
    pub period_start: i64,
    /// `$period_end`, a `TIMESTAMPTZ`: microseconds since 1970-01-01 00:00:00 UTC.
    pub period_end: i64,
}

impl RunParameters {
    /// The value of the run parameter `name`, when it is one.
    #[must_use]
    pub fn value(&self, name: &str) -> Option<SqlValue> {
        match name {
            "run_date" => Some(SqlValue::Date(self.run_date)),
            "run_time" => Some(SqlValue::Timestamp(self.run_time)),
            "period_start" => Some(SqlValue::TimestampTz(self.period_start)),
            "period_end" => Some(SqlValue::TimestampTz(self.period_end)),
            _ => None,
        }
    }
}

impl SqlStep {
    /// Returns the value of each parameter of the step, a run parameter's from `run`, in the
    /// order of [`SqlStep::parameters`], to bind with [`SqlStep::sql`].
    #[must_use]
    pub fn bind(&self, run: &RunParameters) -> Vec<SqlValue> {
        self.parameters
            .iter()
            .filter_map(|name| run.value(name).or_else(|| self.values.get(name).cloned()))
            .collect()
    }
}

/// Reads the `.sql` model at `path` holding `bytes`, parsed by `parser`, as a step.
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying the problems of [`super::check_sql`] when it
/// has any, and with [`LayoutError::Port`] when the parser cannot be reached.
pub fn read_sql_step(
    path: &str,
    bytes: &[u8],
    known: &KnownTables,
    parser: &dyn SqlParser,
) -> Result<SqlStep, LayoutError> {
    let checked = walk_sql(path, bytes, known, parser)?;
    if !checked.problems.is_empty() {
        return Err(LayoutError::Invalid(checked.problems));
    }
    let text = String::from_utf8_lossy(bytes).into_owned();
    let sql = SqlText::external(rewritten(&text, checked.rewrites));
    let value = |name: &String| Some((name.clone(), known.parameter_value(name)?.clone()));
    Ok(SqlStep {
        values: checked.parameters.iter().filter_map(value).collect(),
        macros: known.macro_texts().to_vec(),
        path: path.to_owned(),
        text,
        sql,
        parameters: checked.parameters,
    })
}

/// Returns `text` with each of `rewrites` in its place.
fn rewritten(text: &str, mut rewrites: Vec<Rewrite>) -> String {
    rewrites.sort_unstable();
    rewrites.dedup();
    let mut sql = String::with_capacity(text.len());
    let mut copied = 0;
    for (start, end, replacement) in rewrites {
        if let Some(before) = text.get(copied..start) {
            sql.push_str(before);
            sql.push_str(&replacement);
            copied = end;
        }
    }
    sql.push_str(text.get(copied..).unwrap_or(""));
    sql
}

/// Returns the columns of the result of `step` (MG-REQ-0604). A new in-memory connection of
/// `database`, locked as the one that runs the step (MG-REQ-0134), has the macros of the
/// project (MG-REQ-0643) and holds one empty table per input of `inputs`, by reference (`<model>` or
/// `raw.<table>`) with its columns; DuckDB then describes the step with a typed placeholder
/// for each run parameter and the value of each project parameter (MG-REQ-0694.2). No data
/// exists, so none is read.
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying [`ProjectError::UnpreparableSql`] when DuckDB
/// refuses the step ([`PortError::Refused`]) or its macros read what the session may not
/// ([`PortError::LockRefused`]), and with [`LayoutError::Port`] when the
/// database fails otherwise.
pub fn sql_schema(
    database: &dyn Database,
    step: &SqlStep,
    inputs: &BTreeMap<String, Vec<ResultColumn>>,
) -> Result<Vec<ResultColumn>, LayoutError> {
    let mut session = SchemaSession::open(database, &step.macros)?;
    for (reference, columns) in inputs {
        session.add(reference, columns)?;
    }
    session.describe(step)
}

/// The session [`sql_schema`] describes a step in, for the steps of a whole project: it holds
/// no data.
pub struct SchemaSession {
    connection: Box<dyn DatabaseConnection>,
}

impl SchemaSession {
    /// A new in-memory connection of `database`, locked as the one that runs a step
    /// (MG-REQ-0134), with `macros`, the text of each file of macros (MG-REQ-0643).
    ///
    /// # Errors
    ///
    /// Fails when the connection does.
    pub fn open(database: &dyn Database, macros: &[String]) -> Result<Self, PortError> {
        let mut connection = database.connect(&DatabaseLocation::InMemory)?;
        // The body of a macro may name a file, which a session that runs a step may not read
        // (MG-REQ-0134).
        connection.lock(&SessionLock::default())?;
        for text in macros {
            connection.execute(&SqlText::external(text), &[])?;
        }
        Ok(Self { connection })
    }

    /// Adds the empty table `reference`, `<model>` or `raw.<table>`, with its `columns`.
    ///
    /// # Errors
    ///
    /// Fails when the connection does, or a column has no type of DuckDB.
    pub fn add(&mut self, reference: &str, columns: &[ResultColumn]) -> Result<(), PortError> {
        let (schema, table) = reference
            .split_once('.')
            .map_or((None, reference), |(schema, table)| (Some(schema), table));
        self.connection.create_empty_table(schema, table, columns)
    }

    /// The columns of the result of `step` against the tables added.
    ///
    /// # Errors
    ///
    /// As [`sql_schema`].
    pub fn describe(&mut self, step: &SqlStep) -> Result<Vec<ResultColumn>, LayoutError> {
        let placeholders = step.bind(&RunParameters::default());
        let message = match self.connection.describe(&step.sql, &placeholders) {
            Ok(columns) => return Ok(columns),
            Err(PortError::Refused(message)) => Text::verbatim(message),
            Err(refused @ PortError::LockRefused { .. }) => refused.text(),
            Err(other) => return Err(LayoutError::Port(other)),
        };
        let path = step.path.clone();
        Err(LayoutError::Invalid(vec![ProjectError::UnpreparableSql {
            path,
            message,
        }]))
    }
}

#[cfg(test)]
mod tests {
    use super::every_row;

    /// A comment at the end of the step hides nothing after it.
    #[test]
    fn mg_req_0151_1_a_step_is_put_in_a_query_as_it_is() {
        let query = every_row("SELECT '{x}' AS a -- one");
        assert_eq!(
            query.as_str(),
            "SELECT * FROM (\nSELECT '{x}' AS a -- one\n)"
        );
    }
}
