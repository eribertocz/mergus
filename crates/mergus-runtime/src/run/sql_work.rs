//! The work of a model run by DuckDB in one segment, through `mergus-engine-duckdb`.

use arrow::datatypes::SchemaRef;
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_segment};
use std::path::PathBuf;

use mergus_ports::{Database, DuckLakeCatalog, FileSystem, PostgresSource, SqlText, SqlValue};

use super::{ModelWork, StepContext, StepFailure};

/// One input of a [`SqlWork`].
#[derive(Clone, Debug, PartialEq)]
pub struct SqlInput {
    /// The name the SQL reads it by.
    pub name: String,
    /// Its declared columns and their types.
    pub schema: SchemaRef,
    /// Where its rows are; `None` for an input that is a step of the plan, whose result
    /// file stage 5 gives as shared memory.
    pub boundary: Option<Boundary>,
}

/// A DuckLake catalog the SQL of a [`SqlWork`] reads directly, with the name its errors
/// give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlCatalog {
    /// The catalog: raw's, from [`crate::raw_catalog`].
    pub catalog: DuckLakeCatalog,
    /// The name errors give it: its file, or the reference of its secret, never the
    /// secret's value ([`crate::Catalog::name`]).
    pub name: String,
}

impl SqlCatalog {
    /// `message` with the catalog's metadata, which holds the resolved connection of a
    /// PostgreSQL catalog, replaced by its name (MG-REQ-0515.2).
    #[must_use]
    pub fn redact(&self, message: &str) -> String {
        let metadata = self.catalog.metadata.as_str();
        let connection = ["postgres:", "sqlite:"]
            .into_iter()
            .find_map(|prefix| metadata.strip_prefix(prefix))
            .unwrap_or(metadata);
        [metadata, connection]
            .into_iter()
            .filter(|secret| !secret.is_empty())
            .fold(message.to_owned(), |message, secret| {
                message.replace(secret, &self.name)
            })
    }
}

/// One table a [`SqlWork`] reads in place, as `raw.<name>`, from a source with `raw = false`
/// or a catalog attached under another name (MG-REQ-0517.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InPlaceTable {
    /// The name the SQL reads it by, without `raw.`: `<source>__<table>`.
    pub name: String,
    /// The name its source or catalog is attached as.
    pub alias: String,
    /// The table of the source or catalog.
    pub table: String,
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

/// A model of one DuckDB segment: its SQL, bound parameters, macros, inputs and declared
/// output, run by [`run_segment`] in its own session.
pub struct SqlWork<'a> {
    /// The database the segment's session opens on.
    pub database: &'a dyn Database,
    /// The file system of the boundaries.
    pub files: &'a dyn FileSystem,
    /// The step's SQL.
    pub sql: SqlText,
    /// The values bound to its parameters, in order (MG-REQ-0007).
    pub params: Vec<SqlValue>,
    /// The project's macro texts, in the order they are loaded.
    pub macros: Vec<String>,
    /// Its inputs.
    pub inputs: Vec<SqlInput>,
    /// The DuckLake catalogs its SQL reads directly: raw's when it reads `raw.<table>`.
    /// Each is attached encrypted and read-only, at the run's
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
        let run = |on: &dyn Database| run_segment(on, self.files, &segment, context.cancel);
        let ran = context.on(self.database, run);
        ran.map_err(|error| self.failure(context, &error))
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

    /// Each table read in place as the segment takes it: `(name, alias, table)`.
    fn views(&self) -> Vec<(String, String, String)> {
        self.tables
            .iter()
            .map(|table| (table.name.clone(), table.alias.clone(), table.table.clone()))
            .collect()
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
            params: self.params.clone(),
            macros: self.macros.clone(),
            catalogs: catalogs.collect(),
            snapshot: context.raw_snapshot,
            duckdb_files: self.in_place.files(),
            postgres: self.in_place.postgres_sources(),
            in_place: self.in_place.views(),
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

    /// The failure of the step of `context` because of `error`, without a secret.
    pub(super) fn failure(&self, context: &StepContext<'_>, error: &EngineError) -> StepFailure {
        StepFailure {
            name: context.model.to_owned(),
            code: Self::code(error),
            message: self.redact(error.to_string()),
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
                name: context.model.to_owned(),
                code: None,
                message: format!("internal error: no result for `{name}`"),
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
                name: input.name.clone(),
                schema: input.schema.clone(),
                boundary,
            })
        };
        self.inputs.iter().map(table).collect()
    }

    /// `message` with the resolved connection of each of its catalogs replaced by the
    /// catalog's name (MG-REQ-0515.2), and each catalog the segment could not attach named
    /// by that name rather than its alias; then with the connection of each PostgreSQL
    /// source it reads in place replaced by the source's name; last with the alias each
    /// source it reads in place is attached as replaced by the source's name, and the alias
    /// each catalog is attached as by `raw`, the name its SQL reads it by (MG-REQ-0517.1).
    /// An alias is replaced only as a whole word, never inside a longer name.
    fn redact(&self, message: String) -> String {
        let message = self.catalogs.iter().fold(message, |message, raw| {
            let alias = format!("catalog `{}`", raw.catalog.alias);
            raw.redact(&message)
                .replace(&alias, &format!("catalog `{}`", raw.name))
        });
        let message = self
            .in_place
            .postgres
            .iter()
            .filter(|source| !source.postgres.connection.is_empty())
            .fold(message, |message, source| {
                message.replace(source.postgres.connection.as_str(), &source.shown)
            });
        // The longest first, so that an alias that begins another is not replaced inside it.
        let mut aliases = self.in_place.aliases();
        aliases.extend(
            self.catalogs
                .iter()
                .map(|raw| (raw.catalog.alias.as_str(), crate::RAW_ALIAS)),
        );
        aliases.retain(|(alias, name)| !alias.is_empty() && alias != name);
        aliases.sort_by_key(|(alias, _)| std::cmp::Reverse(alias.len()));
        aliases.into_iter().fold(message, |message, (alias, name)| {
            replace_word(&message, alias, name)
        })
    }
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
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use arrow::datatypes::Schema;
    use mergus_ports::{DuckLakeCatalog, PostgresSource, SqlText};
    use mergus_sim::{DatabaseFaults, SimDatabase, SimFileSystem};

    use super::{InPlace, InPlacePostgres, SqlCatalog, SqlWork, replace_word};

    /// `message` as a work over `catalogs` that reads `in_place` reports it.
    fn redacted(catalogs: Vec<SqlCatalog>, in_place: InPlace, message: &str) -> String {
        let database = SimDatabase::new(0, DatabaseFaults::default());
        let files = SimFileSystem::new();
        let work = SqlWork {
            database: &database,
            files: &files,
            sql: SqlText::default(),
            params: Vec::new(),
            macros: Vec::new(),
            inputs: Vec::new(),
            catalogs,
            in_place,
            output: Arc::new(Schema::empty()),
        };
        work.redact(message.to_owned())
    }

    #[test]
    fn a_query_over_a_postgres_source_does_not_show_its_connection() {
        let connection = "postgresql://erp:hunter2@db.internal/erp";
        let source = PostgresSource {
            alias: "mergus_source_erp".to_owned(),
            connection: connection.to_owned(),
            max_connections: 1,
            query_timeout: Duration::from_secs(1),
        };
        let in_place = InPlace {
            postgres: vec![InPlacePostgres {
                source: "erp".to_owned(),
                postgres: source,
                shown: "`erp` (`secret:erp`)".to_owned(),
            }],
            ..InPlace::default()
        };
        let message = format!("IO Error: Unable to connect to {connection}: timeout");
        assert_eq!(
            redacted(Vec::new(), in_place, &message),
            "IO Error: Unable to connect to `erp` (`secret:erp`): timeout"
        );
    }

    #[test]
    fn the_raw_catalog_alias_is_shown_as_raw() {
        let catalog = SqlCatalog {
            catalog: DuckLakeCatalog {
                alias: "mergus_raw".to_owned(),
                metadata: "raw.ducklake".to_owned(),
                data_path: "raw.files".to_owned(),
            },
            name: "raw.ducklake".to_owned(),
        };
        let message = "Catalog Error: Table with name t does not exist in mergus_raw.main";
        assert_eq!(
            redacted(vec![catalog], InPlace::default(), message),
            "Catalog Error: Table with name t does not exist in raw.main"
        );
    }

    #[test]
    fn an_alias_is_replaced_as_a_whole_word_only() {
        let alias = "mergus_source_erp";
        let message =
            "\"mergus_source_erp\".t, mergus_source_mergus_source_erp, mergus_source_erp2";
        assert_eq!(
            replace_word(message, alias, "erp"),
            "\"erp\".t, mergus_source_mergus_source_erp, mergus_source_erp2"
        );
        assert_eq!(replace_word("mergus_source_erp", alias, "erp"), "erp");
        assert_eq!(
            replace_word("é mergus_source_erpé", alias, "erp"),
            "é mergus_source_erpé"
        );
    }
}
