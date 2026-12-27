//! A simulated DuckDB: results recorded from the real one, with errors (MG-REQ-0194,
//! MG-REQ-0196).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use arrow::record_batch::RecordBatch;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    LoadedExtension, MacroRun, Message, Operation, Place, PortError, PortName, ResultColumn,
    SqlText, SqlValue,
};

use crate::rng::{Rate, SimRng, lock};

/// The database faults to inject, drawn before each call of a connection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DatabaseFaults {
    /// How often a call fails.
    pub error: Rate,
}

/// What the real database answered to one statement.
#[derive(Clone, Debug)]
enum Answer {
    /// The number of rows a statement changed.
    Changed(usize),
    /// The rows of a query.
    Rows(Vec<RecordBatch>),
}

#[derive(Debug)]
struct Shared {
    faults: DatabaseFaults,
    rng: Mutex<SimRng>,
    answers: Mutex<Vec<(String, Vec<SqlValue>, Answer)>>,
    appended: Mutex<BTreeMap<String, Vec<RecordBatch>>>,
    attached: Mutex<Vec<DuckLakeCatalog>>,
    encrypted: Mutex<Vec<(DuckLakeCatalog, DuckLakeAccess)>>,
    unencrypted: Mutex<Vec<String>>,
    extensions: Mutex<BTreeMap<Extension, String>>,
    executed: Mutex<Vec<(String, Vec<SqlValue>)>>,
    queried: Mutex<Vec<(String, Vec<SqlValue>)>>,
    schemas: Mutex<Vec<(String, Vec<SqlValue>, Described)>>,
    described: Mutex<Vec<(String, Vec<SqlValue>)>>,
    created: Mutex<Vec<CreatedTable>>,
    macro_runs: Mutex<BTreeMap<String, MacroRun>>,
}

/// What the real database answered when it described a query: its columns, or its refusal.
type Described = Result<Vec<ResultColumn>, String>;

/// An empty table created with [`DatabaseConnection::create_empty_table`]: its schema, name
/// and columns.
pub type CreatedTable = (Option<String>, String, Vec<ResultColumn>);

impl Shared {
    /// Draws the error fault of one call on `what`.
    fn enter(&self, what: &str) -> Result<(), PortError> {
        if lock(&self.rng).hits(self.faults.error) {
            return Err(PortError::Failed(Message::said(format!(
                "simulated database error on {what}"
            ))));
        }
        Ok(())
    }

    /// Returns the answer recorded for `sql` with `params`.
    fn answer(&self, sql: &SqlText, params: &[SqlValue]) -> Result<Answer, PortError> {
        self.enter(sql.as_str())?;
        lock(&self.answers)
            .iter()
            .find(|(recorded, bound, _)| recorded == sql.as_str() && bound.as_slice() == params)
            .map(|(_, _, answer)| answer.clone())
            .ok_or_else(|| unrecorded(format!("a recorded result for `{sql}`")))
    }
}

/// Answers each statement with the result recorded for its SQL text and parameters, and
/// fails with [`PortError::NotFound`] for a statement that has none. Appended batches and
/// attached catalogs are kept for the test to inspect, as is every statement run with
/// [`DatabaseConnection::execute`]. An extension loads only when its version was recorded.
/// Every connection shares them.
#[derive(Clone, Debug)]
pub struct SimDatabase {
    shared: Arc<Shared>,
}

impl SimDatabase {
    /// Returns a database with no recorded result, drawing its faults from `seed`.
    #[must_use]
    pub fn new(seed: u64, faults: DatabaseFaults) -> Self {
        Self {
            shared: Arc::new(Shared {
                faults,
                rng: Mutex::new(SimRng::new(seed)),
                answers: Mutex::new(Vec::new()),
                appended: Mutex::new(BTreeMap::new()),
                attached: Mutex::new(Vec::new()),
                encrypted: Mutex::new(Vec::new()),
                unencrypted: Mutex::new(Vec::new()),
                extensions: Mutex::new(BTreeMap::new()),
                executed: Mutex::new(Vec::new()),
                queried: Mutex::new(Vec::new()),
                schemas: Mutex::new(Vec::new()),
                described: Mutex::new(Vec::new()),
                created: Mutex::new(Vec::new()),
                macro_runs: Mutex::new(BTreeMap::new()),
            }),
        }
    }

    /// Records that the real database changed `changed` rows for `sql` with `params`.
    pub fn record_execute(&self, sql: impl Into<String>, params: Vec<SqlValue>, changed: usize) {
        self.record(sql.into(), params, Answer::Changed(changed));
    }

    /// Records the rows the real database returned for `sql` with `params`.
    pub fn record_query(
        &self,
        sql: impl Into<String>,
        params: Vec<SqlValue>,
        rows: Vec<RecordBatch>,
    ) {
        self.record(sql.into(), params, Answer::Rows(rows));
    }

    /// Records the columns the real database gave when it described `sql` with `params`
    /// (MG-REQ-0604), replacing earlier ones.
    pub fn record_describe(
        &self,
        sql: impl Into<String>,
        params: Vec<SqlValue>,
        columns: Vec<ResultColumn>,
    ) {
        self.record_described(sql.into(), params, Ok(columns));
    }

    /// Records that the real database refused `sql` with `params` ([`PortError::Refused`]),
    /// with `message`, when it described it, replacing an earlier answer.
    pub fn record_describe_failure(
        &self,
        sql: impl Into<String>,
        params: Vec<SqlValue>,
        message: impl Into<String>,
    ) {
        self.record_described(sql.into(), params, Err(message.into()));
    }

    fn record_described(&self, sql: String, params: Vec<SqlValue>, answer: Described) {
        let mut schemas = lock(&self.shared.schemas);
        schemas.retain(|(recorded, bound, _)| *recorded != sql || *bound != params);
        schemas.push((sql, params, answer));
    }

    /// Records that the real database reported `version` for `extension` once loaded.
    pub fn record_extension(&self, extension: Extension, version: impl Into<String>) {
        lock(&self.shared.extensions).insert(extension, version.into());
    }

    /// Returns every statement run with [`DatabaseConnection::execute`], with its
    /// parameters, in order, whether it succeeded or not.
    #[must_use]
    pub fn executed(&self) -> Vec<(String, Vec<SqlValue>)> {
        lock(&self.shared.executed).clone()
    }

    /// Returns every query run with [`DatabaseConnection::query_arrow`], with its
    /// parameters, in order, whether it succeeded or not.
    #[must_use]
    pub fn queried(&self) -> Vec<(String, Vec<SqlValue>)> {
        lock(&self.shared.queried).clone()
    }

    /// Returns every query given to [`DatabaseConnection::describe`], with its parameters,
    /// in order, whether it succeeded or not.
    #[must_use]
    pub fn described(&self) -> Vec<(String, Vec<SqlValue>)> {
        lock(&self.shared.described).clone()
    }

    /// Returns every table created with [`DatabaseConnection::create_empty_table`], in order.
    #[must_use]
    pub fn created(&self) -> Vec<CreatedTable> {
        lock(&self.shared.created).clone()
    }

    /// Returns the batches appended to `table`, in order.
    #[must_use]
    pub fn appended(&self, table: &str) -> Vec<RecordBatch> {
        lock(&self.shared.appended)
            .get(table)
            .cloned()
            .unwrap_or_default()
    }

    /// Returns the DuckLake catalogs attached, in order.
    #[must_use]
    pub fn attached(&self) -> Vec<DuckLakeCatalog> {
        lock(&self.shared.attached).clone()
    }

    /// Returns the DuckLake catalogs attached with the `ENCRYPTED` option, in order.
    #[must_use]
    pub fn attached_encrypted(&self) -> Vec<DuckLakeCatalog> {
        lock(&self.shared.encrypted)
            .iter()
            .map(|(catalog, _)| catalog.clone())
            .collect()
    }

    /// Returns how each DuckLake catalog attached with the `ENCRYPTED` option was attached,
    /// in the order of [`SimDatabase::attached_encrypted`].
    #[must_use]
    pub fn encrypted_access(&self) -> Vec<DuckLakeAccess> {
        lock(&self.shared.encrypted)
            .iter()
            .map(|(_, access)| *access)
            .collect()
    }

    /// Records that the DuckLake catalog whose metadata database is `metadata` exists and is
    /// not encrypted: attaching it with the `ENCRYPTED` option fails with
    /// [`PortError::UnencryptedCatalog`], as DuckLake refuses it (MG-REQ-0515.3).
    pub fn record_unencrypted(&self, metadata: impl Into<String>) {
        lock(&self.shared.unencrypted).push(metadata.into());
    }

    /// Records what the real database's sandboxed session showed when it ran the macro file
    /// `script` (MG-REQ-0641), replacing an earlier answer.
    pub fn record_macro_run(&self, script: impl Into<String>, run: MacroRun) {
        lock(&self.shared.macro_runs).insert(script.into(), run);
    }

    /// Records `answer` for `sql` with `params`, replacing an earlier one.
    fn record(&self, sql: String, params: Vec<SqlValue>, answer: Answer) {
        let mut answers = lock(&self.shared.answers);
        answers.retain(|(recorded, bound, _)| *recorded != sql || *bound != params);
        answers.push((sql, params, answer));
    }
}

impl Database for SimDatabase {
    fn connect(
        &self,
        _location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(SimConnection {
            shared: Arc::clone(&self.shared),
            loaded: Vec::new(),
        }))
    }

    /// Fails with [`PortError::NotFound`] when nothing was recorded for `script`.
    fn run_macros(&self, script: &SqlText) -> Result<MacroRun, PortError> {
        self.shared.enter(script.as_str())?;
        lock(&self.shared.macro_runs)
            .get(script.as_str())
            .cloned()
            .ok_or_else(|| unrecorded(format!("a recorded macro run for `{script}`")))
    }
}

/// A connection of [`SimDatabase`].
struct SimConnection {
    shared: Arc<Shared>,
    loaded: Vec<LoadedExtension>,
}

impl DatabaseConnection for SimConnection {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            shared: Arc::clone(&self.shared),
            loaded: self.loaded.clone(),
        }))
    }

    /// Fails with [`PortError::NotFound`] when the recorded result is rows, not a count.
    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        lock(&self.shared.executed).push((sql.to_string(), params.to_vec()));
        match self.shared.answer(sql, params)? {
            Answer::Changed(changed) => Ok(changed),
            Answer::Rows(_) => Err(unrecorded(format!("a recorded count for `{sql}`"))),
        }
    }

    /// Fails with [`PortError::NotFound`] when the recorded result is a count, not rows.
    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        lock(&self.shared.queried).push((sql.to_string(), params.to_vec()));
        match self.shared.answer(sql, params)? {
            Answer::Rows(rows) => Ok(rows),
            Answer::Changed(_) => Err(unrecorded(format!("recorded rows for `{sql}`"))),
        }
    }

    /// Replays the recorded batches one by one, each `each` call before the next batch.
    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        for batch in self.query_arrow(sql, params)? {
            each(batch)?;
        }
        Ok(())
    }

    /// Fails with [`PortError::NotFound`] when nothing was recorded for `sql` with `params`,
    /// and with [`PortError::Refused`] when a refusal was.
    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        lock(&self.shared.described).push((sql.to_string(), params.to_vec()));
        self.shared.enter(sql.as_str())?;
        lock(&self.shared.schemas)
            .iter()
            .find(|(recorded, bound, _)| recorded == sql.as_str() && bound.as_slice() == params)
            .map(|(_, _, answer)| answer.clone().map_err(PortError::Refused))
            .unwrap_or_else(|| Err(unrecorded(format!("a recorded schema for `{sql}`"))))
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        self.shared.enter(table)?;
        lock(&self.shared.created).push((
            schema.map(str::to_owned),
            table.to_owned(),
            columns.to_vec(),
        ));
        Ok(())
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.shared.enter(table)?;
        lock(&self.shared.appended)
            .entry(table.to_owned())
            .or_default()
            .push(batch.clone());
        Ok(())
    }

    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.shared.enter(&catalog.alias)?;
        lock(&self.shared.attached).push(catalog.clone());
        Ok(())
    }

    /// Fails with [`PortError::UnencryptedCatalog`] for a catalog recorded with
    /// [`SimDatabase::record_unencrypted`].
    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.shared.enter(&catalog.alias)?;
        if lock(&self.shared.unencrypted).contains(&catalog.metadata) {
            return Err(PortError::UnencryptedCatalog {
                catalog: catalog.metadata.clone(),
            });
        }
        lock(&self.shared.encrypted).push((catalog.clone(), *access));
        Ok(())
    }

    /// Fails with [`PortError::NotFound`] when no version was recorded for `extension`.
    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.shared.enter(extension.name())?;
        let version = lock(&self.shared.extensions)
            .get(&extension)
            .cloned()
            .ok_or_else(|| unrecorded(format!("a recorded version of `{}`", extension.name())))?;
        self.loaded.retain(|loaded| loaded.extension != extension);
        self.loaded.push(LoadedExtension { extension, version });
        Ok(())
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.loaded.clone()
    }
}

/// The failure of a call the test did not record.
fn unrecorded(what: String) -> PortError {
    PortError::NotFound(Place::new(PortName::Database, Operation::AnswerFrom, what))
}
