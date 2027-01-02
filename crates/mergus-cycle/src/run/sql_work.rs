//! The work of a model run by DuckDB in one segment, through `mergus-engine-duckdb`.

use arrow::datatypes::SchemaRef;
use mergus_contracts::{Text, Told, text};
use mergus_engine_duckdb::{
    Boundary, EngineError, Segment, Table, Transport, View, run_segment, run_shaped_segment,
};
use mergus_load::{RAW, SqlCatalog};
use mergus_plan::StepFailure;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use mergus_ports::{Database, FileSystem, PostgresSource, ResultColumn, SqlText, said_of};
use mergus_project::{Declaration, Fault, Rule, check_result, code_alone};

use super::{ModelWork, StepContext};
use crate::preview::carried_result;

/// The variable of a message that names a catalog.
const CATALOG: &str = "catalog";

/// A name that the SQL of a [`SqlWork`] reads a table by (MG-REQ-0388).
#[derive(Clone, Debug, PartialEq)]
pub struct SqlRead {
    /// The name.
    pub name: String,
    /// The table.
    pub table: String,
    /// The columns that the SQL sees of it.
    pub columns: SchemaRef,
}

/// The columns that a query has to give, when only its data say which ones it gives.
#[derive(Clone, Debug, PartialEq)]
pub enum Shaped {
    /// Those of a declaration, whose code it is.
    Declared(Box<Declaration>),
    /// Any, told here: it is a step of a preview, which declares none.
    Any(Arc<OnceLock<Vec<ResultColumn>>>),
}

/// The result of a model that a [`SqlWork`] reads.
#[derive(Clone, Debug, PartialEq)]
pub struct SqlInput {
    /// The model.
    pub name: String,
    /// Its declared columns and their types.
    pub schema: SchemaRef,
    /// Where its rows are; `None` for an input that is a step of the plan, whose result
    /// file stage 5 gives as shared memory.
    pub boundary: Option<Boundary>,
}

/// One raw table that a [`SqlWork`] reads: of the store, or of a source with `raw = false`
/// (MG-REQ-0517.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InPlaceTable {
    /// Its name in lowercase, `raw.<table>`.
    pub name: String,
    /// Where it is: the name its store or source is attached as, then its schema when it has
    /// one, and its name there.
    pub place: Vec<String>,
}

/// A DuckDB file source a [`SqlWork`] reads in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InPlaceFile {
    /// The source's name, which its errors give.
    pub source: String,
    /// The name it is attached as.
    pub alias: String,
    /// Its file.
    pub path: PathBuf,
}

/// A PostgreSQL source a [`SqlWork`] reads in place.
#[derive(Clone, Debug)]
pub struct InPlacePostgres {
    /// The source's name, which its errors give instead of [`PostgresSource::alias`].
    pub source: String,
    /// How it is attached, with the value of its secret.
    pub postgres: PostgresSource,
    /// The name its errors give it: the source and the reference of its secret, never the
    /// secret's value.
    pub shown: String,
}

/// The sources a [`SqlWork`] reads in place, each attached read-only in its segment's session.
#[derive(Clone, Debug, Default)]
pub struct InPlace {
    /// Each DuckDB file source.
    pub duckdb_files: Vec<InPlaceFile>,
    /// Each PostgreSQL source.
    pub postgres: Vec<InPlacePostgres>,
    /// The tables read in place.
    pub tables: Vec<InPlaceTable>,
}

/// A model of one DuckDB segment: its SQL, its inputs and its declared output, run by [`run_segment`] in its own session.
pub struct SqlWork<'a> {
    /// The database the segment's session opens on.
    pub database: &'a dyn Database,
    /// The file system of the boundaries.
    pub files: &'a dyn FileSystem,
    /// The step's SQL.
    pub sql: SqlText,
    /// The columns that it has to give, when only its data say which ones it gives
    /// (MG-REQ-0630.5).
    pub shaped: Option<Shaped>,
    /// The file of the text of the person, which its errors name; `None` for a query that nobody
    /// wrote.
    pub path: Option<String>,
    /// Whether no message may hold a value that it reads: it reads or gives personal data.
    pub personal: bool,
    /// The names that its SQL reads.
    pub reads: Vec<SqlRead>,
    /// The results that it reads.
    pub inputs: Vec<SqlInput>,
    /// The store its SQL reads raw from, when it does, attached read-only at the run's
    /// [`StepContext::raw_snapshot`].
    pub catalogs: Vec<SqlCatalog>,
    /// The sources its SQL reads in place (MG-REQ-0517.1).
    pub in_place: InPlace,
    /// Its declared output columns and their types.
    pub output: SchemaRef,
}

impl ModelWork for SqlWork<'_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let segment = self.segment(context)?;
        let faults = RefCell::new(Vec::new());
        let run = |on: &dyn Database| {
            let (query, by_columns): (_, &dyn Fn(&[ResultColumn]) -> _) = match &self.shaped {
                None => return run_segment(on, self.files, &segment, context.cancel),
                Some(Shaped::Declared(declaration)) => (&code_alone(declaration), &|given| {
                    let found = check_result(declaration, given);
                    let is_expected = found.is_empty();
                    faults.replace(found);
                    is_expected.then(|| (self.sql.clone(), self.output.clone()))
                }),
                Some(Shaped::Any(told)) => (&self.sql, &|given| {
                    told.get_or_init(|| given.to_vec());
                    Some(carried_result(&self.sql, given))
                }),
            };
            let shaped = (&segment, (query, by_columns));
            run_shaped_segment(on, self.files, shaped, context.cancel)
        };
        let ran = context.on(self.database, run);
        ran.map_err(|error| match faults.take().first() {
            Some(fault) => broken(context.model, fault.rule.code(), fault),
            None => self.failure(context, &error),
        })
    }
}

impl InPlace {
    /// Each DuckDB file source as the segment takes it: `(alias, path, name)`.
    fn files(&self) -> Vec<(String, PathBuf, String)> {
        self.duckdb_files
            .iter()
            .map(|file| {
                let name = format!("`{}`", file.source);
                (file.alias.clone(), file.path.clone(), name)
            })
            .collect()
    }

    /// Each PostgreSQL source as the segment takes it: `(source, name)`.
    fn postgres_sources(&self) -> Vec<(PostgresSource, String)> {
        self.postgres
            .iter()
            .map(|source| (source.postgres.clone(), source.shown.clone()))
            .collect()
    }

    /// Each source as `(alias, name)`: the name it is attached as, and its own.
    fn aliases(&self) -> Vec<(&str, &str)> {
        let files = self
            .duckdb_files
            .iter()
            .map(|file| (file.alias.as_str(), file.source.as_str()));
        let postgres = self
            .postgres
            .iter()
            .map(|source| (source.postgres.alias.as_str(), source.source.as_str()));
        files.chain(postgres).collect()
    }

    /// Where the raw table `name` is, when it is one of these.
    fn place(&self, name: &str) -> Option<Vec<String>> {
        let name = name.to_lowercase();
        let found = self.tables.iter().find(|table| table.name == name);
        found.map(|table| table.place.clone())
    }
}

/// The code of a DuckDB file source that cannot be attached, as its extraction reports it:
/// DuckDB refuses a file of another format (MG-REQ-0410).
const DUCKDB_FILE_NOT_ATTACHED: &str = "MG-0404";

/// The code of a PostgreSQL source that cannot be reached, as its extraction reports it.
const SOURCE_UNREACHABLE: &str = "MG-0408";

impl SqlWork<'_> {
    /// The segment of the step of `context`, whose output is its result.
    pub(super) fn segment(&self, context: &StepContext<'_>) -> Result<Segment, StepFailure> {
        let catalogs = self.catalogs.iter().map(|raw| raw.catalog.clone());
        Ok(Segment {
            sql: self.sql.clone(),
            catalogs: catalogs.collect(),
            snapshot: context.raw_snapshot,
            duckdb_files: self.in_place.files(),
            postgres: self.in_place.postgres_sources(),
            views: self.reads.iter().map(|read| self.view(read)).collect(),
            inputs: self.tables(context)?,
            output: Table {
                name: context.model.to_owned(),
                schema: self.output.clone(),
                boundary: Boundary {
                    transport: Transport::SharedMemory,
                    path: context.output.to_path_buf(),
                },
            },
        })
    }

    /// The view of `read`: over the raw table where it is, or over the result of the model.
    fn view(&self, read: &SqlRead) -> View {
        let place = self.in_place.place(&read.table);
        View {
            name: read.name.clone(),
            place: place.unwrap_or_else(|| vec![held(&read.table)]),
            columns: read.columns.clone(),
        }
    }

    /// The failure of the step of `context` because of `error`, without a secret, and without
    /// what DuckDB says of the values when they may be of personal data. A text that fails when it
    /// runs breaks `T202`, at the line that DuckDB says.
    pub(super) fn failure(&self, context: &StepContext<'_>, error: &EngineError) -> StepFailure {
        let says_values = matches!(
            error,
            EngineError::Sql { .. } | EngineError::Unrepresentable { .. }
        );
        let fault = |line, detail| Fault {
            rule: Rule::T202,
            path: self.path.clone().unwrap_or_default(),
            line,
            column: None,
            detail,
        };
        if self.personal && says_values {
            let detail = text!("cycle-not-told");
            return broken(context.model, "MG-0708", &fault(None, detail));
        }
        if let (EngineError::Sql { message, .. }, Some(_)) = (error, &self.path) {
            let said = self.redact(message).to_string();
            let (said, line) = said_of(&said);
            // The query starts at the second line of what DuckDB computes.
            let line = line.and_then(|line| line.checked_sub(1));
            let detail = text!("cycle-not-computed", error = said);
            return broken(context.model, "MG-0708", &fault(line, detail));
        }
        StepFailure {
            rule: None,
            name: context.model.to_owned(),
            code: Self::code(error),
            message: self.redact(&error.text()),
        }
    }

    /// The code of `error`: the engine's, else, for a source the segment could not attach,
    /// the code attaching it at extraction reports, else its port error's.
    fn code(error: &EngineError) -> Option<&'static str> {
        match error {
            EngineError::DuckDbFileNotAttached { .. } => Some(DUCKDB_FILE_NOT_ATTACHED),
            EngineError::PostgresNotAttached { .. } => Some(SOURCE_UNREACHABLE),
            EngineError::Port(port) => port.code(),
            other => other.code(),
        }
    }

    /// The table of each input: at its boundary, or at the result `context` gives a step of
    /// the plan.
    fn tables(&self, context: &StepContext<'_>) -> Result<Vec<Table>, StepFailure> {
        let result = |name: &String| {
            let path = context.inputs.get(name).cloned();
            path.ok_or_else(|| StepFailure {
                rule: None,
                name: context.model.to_owned(),
                code: None,
                message: text!("cycle-internal", detail = text!("cycle-no-result", name)),
            })
        };
        let table = |input: &SqlInput| {
            let boundary = match &input.boundary {
                Some(boundary) => boundary.clone(),
                None => Boundary {
                    transport: Transport::SharedMemory,
                    path: result(&input.name)?,
                },
            };
            Ok(Table {
                name: held(&input.name),
                schema: input.schema.clone(),
                boundary,
            })
        };
        self.inputs.iter().map(table).collect()
    }

    /// `message` with each catalog the segment could not attach named by the catalog's name
    /// rather than its alias (MG-REQ-0515.2); then with the connection of each PostgreSQL
    /// source it reads in place replaced by the source's name; last with the alias each
    /// source it reads in place is attached as replaced by the source's name, and the schema
    /// raw of the store by `raw` (MG-REQ-0517.1).
    /// An alias is replaced only as a whole word, never inside a longer name.
    fn redact(&self, message: &Text) -> Text {
        message.rewritten(&|name, text| {
            let not_attached = self.catalogs.iter().find(|raw| raw.catalog.alias == text);
            match not_attached {
                Some(raw) if name == CATALOG => raw.name.clone(),
                _ => self.renamed(text),
            }
        })
    }

    /// `message` with the names of [`SqlWork::redact`] for its sources and its aliases.
    fn renamed(&self, message: &str) -> String {
        let message = self
            .in_place
            .postgres
            .iter()
            .filter(|source| !source.postgres.connection.is_empty())
            .fold(message.to_owned(), |message, source| {
                message.replace(source.postgres.connection.as_str(), &source.shown)
            });
        // The longest first, so that an alias that begins another is not replaced inside it.
        let stores: Vec<String> = self
            .catalogs
            .iter()
            .map(|store| format!("{}.{RAW}", store.catalog.alias))
            .collect();
        let mut aliases = self.in_place.aliases();
        aliases.extend(stores.iter().map(|raw| (raw.as_str(), RAW)));
        aliases.retain(|(alias, name)| !alias.is_empty() && alias != name);
        aliases.sort_by_key(|(alias, _)| std::cmp::Reverse(alias.len()));
        aliases.into_iter().fold(message, |message, (alias, name)| {
            replace_word(&message, alias, name)
        })
    }
}

/// The failure of `model` because its code breaks `fault`, with the code `code`.
fn broken(model: &str, code: &'static str, fault: &Fault) -> StepFailure {
    StepFailure {
        name: model.to_owned(),
        code: Some(code),
        rule: Some(fault.rule.to_string()),
        message: fault.text(),
    }
}

/// The name that a segment holds the result of the model `name` by: no name of a query has a
/// space, so none is hidden by it.
fn held(name: &str) -> String {
    format!("result {name}")
}

/// `message` with each occurrence of `word` that is a whole word replaced by `by`: one that
/// no letter, digit or underscore precedes or follows.
fn replace_word(message: &str, word: &str, by: &str) -> String {
    let in_word = |character: char| character.is_alphanumeric() || character == '_';
    if word.is_empty() {
        return message.to_owned();
    }
    let mut replaced = String::with_capacity(message.len());
    let mut rest = message;
    let mut before = None;
    while let Some(at) = rest.find(word) {
        let (head, tail) = rest.split_at(at);
        let after = &tail[word.len()..];
        let preceded = head.chars().next_back().or(before).is_some_and(in_word);
        let followed = after.chars().next().is_some_and(in_word);
        replaced.push_str(head);
        replaced.push_str(if preceded || followed { word } else { by });
        before = word.chars().next_back();
        rest = after;
    }
    replaced.push_str(rest);
    replaced
}

#[cfg(test)]
mod tests;
