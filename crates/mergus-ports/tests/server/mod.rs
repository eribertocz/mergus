//! A PostgreSQL that the tests of every crate can use without a server: each of its schemas is a
//! SQLite file, and it answers the statements that Mergus sends to a server itself. Each crate
//! includes this file. The tests of `mergus-cli` with containers use a real one.

#![allow(dead_code, reason = "each crate uses a part of the server")]

mod session;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mergus_ports::real::{RealDatabase, RealEnvironment};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Environment as _, Extension, Message,
    PortError, SqlValue, sql,
};

use session::Session;

/// The connection of the server. Its password must be in nothing that Mergus tells.
pub const CONNECTION: &str = "host=localhost dbname=lake password=told-to-nobody";

/// The words of its password.
pub const PASSWORD: &str = "told-to-nobody";

/// A PostgreSQL with one database, over the DuckDB of the machine.
#[derive(Clone)]
pub struct Server {
    engine: RealDatabase,
    folder: PathBuf,
    state: Arc<Mutex<State>>,
}

/// What the server knows beside the rows of its tables.
#[derive(Default)]
struct State {
    schemas: BTreeMap<String, Schema>,
    /// How many schemas it made: each has a file of its own.
    made: usize,
    /// The schemas where a person made something that is not a table.
    held: BTreeSet<String>,
    locks: BTreeMap<String, Lock>,
    /// It answers no connection.
    is_down: bool,
    /// The user may not make a schema.
    is_read_only: bool,
    /// The statements that fail, by a part of their text.
    refused: Vec<String>,
    /// The statements that meet another writer, by a part of their text, and how many times.
    contended: BTreeMap<String, usize>,
}

#[derive(Clone, Default)]
struct Schema {
    file: PathBuf,
    comment: Option<String>,
}

/// Who holds an advisory lock.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lock {
    Alone,
    Shared(usize),
}

impl Server {
    /// An empty server that keeps its files in `folder`.
    pub fn new(folder: &Path) -> Self {
        Self {
            engine: RealDatabase::new(&RealEnvironment.cache_dir().unwrap()),
            folder: folder.to_path_buf(),
            state: Arc::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The same server for the next command, which is another process and has a DuckDB of its own.
    pub fn next_command(&mut self) {
        self.engine = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    }

    /// How many times the DuckDB of this command loaded an extension.
    pub fn loads(&self) -> usize {
        self.engine.loads()
    }

    /// The names of its schemas, sorted.
    pub fn schemas(&self) -> Vec<String> {
        self.state().schemas.keys().cloned().collect()
    }

    /// The comment of the schema `name`.
    pub fn comment(&self, name: &str) -> Option<String> {
        self.state().schemas.get(name)?.comment.clone()
    }

    /// Makes the schema `name` with the comment `comment`.
    pub fn make(&self, name: &str, comment: Option<&str>) {
        let folder = self.folder.clone();
        let mut state = self.state();
        state.make(&folder, name);
        let schema = state.schemas.get_mut(name).unwrap();
        schema.comment = comment.map(str::to_owned);
    }

    /// Gives the schema `name` a function that a person made.
    pub fn hold(&self, name: &str) {
        self.state().held.insert(name.to_owned());
    }

    /// Stops the server, or starts it again.
    pub fn stop(&self, is_down: bool) {
        self.state().is_down = is_down;
    }

    /// Takes from the user the right to make a schema.
    pub fn read_only(&self) {
        self.state().is_read_only = true;
    }

    /// Makes every statement that holds `text` fail from now on.
    pub fn refuse(&self, text: &str) {
        self.state().refused.push(text.to_owned());
    }

    /// Makes the next `times` statements that hold `text` meet another writer.
    pub fn contend(&self, text: &str, times: usize) {
        self.state().contended.insert(text.to_owned(), times);
    }

    /// Refuses no statement any more.
    pub fn allow_all(&self) {
        self.state().refused.clear();
    }

    /// Removes the schema `name` with all it holds.
    pub fn forget(&self, name: &str) {
        let mut state = self.state();
        state.schemas.remove(name);
        state.held.remove(name);
    }

    /// Fails for a statement that it was told to refuse, or that meets another writer.
    fn allow(&self, statement: &str) -> Result<(), PortError> {
        for (text, left) in &mut self.state().contended {
            if *left > 0 && statement.contains(text) {
                *left -= 1;
                let detail = "deadlock detected".to_owned();
                return Err(PortError::Contended { detail });
            }
        }
        match self
            .state()
            .refused
            .iter()
            .find(|text| statement.contains(*text))
        {
            Some(text) => Err(failed(&format!("permission denied: {text}"))),
            None => Ok(()),
        }
    }

    /// Whether the schema `name` holds something: a table, or what a person made.
    fn holds(&self, name: &str) -> Result<bool, PortError> {
        if self.state().held.contains(name) {
            return Ok(true);
        }
        let Some(file) = self.file(name) else {
            return Ok(false);
        };
        let mut session = self.engine.connect_own()?;
        session.load_extension(Extension::Sqlite)?;
        let attach = sql!("ATTACH ? AS looked (TYPE sqlite)");
        let place = SqlValue::Text(file.display().to_string());
        session.execute(&attach, &[place])?;
        let tables = sql!("FROM duckdb_tables() WHERE database_name = 'looked'");
        let found = session.query_arrow(&tables, &[])?;
        Ok(found.iter().any(|batch| batch.num_rows() > 0))
    }

    /// The file of the schema `name`, when the server has it.
    fn file(&self, name: &str) -> Option<PathBuf> {
        let state = self.state();
        state.schemas.get(name).map(|schema| schema.file.clone())
    }
}

impl State {
    fn make(&mut self, folder: &Path, name: &str) {
        if !self.schemas.contains_key(name) {
            self.made += 1;
            let file = folder.join(format!("schema-{}.sqlite", self.made));
            let comment = None;
            self.schemas
                .insert(name.to_owned(), Schema { file, comment });
        }
    }

    /// Takes the lock `key`, `alone` or with others, and returns whether it was free.
    fn lock(&mut self, key: &str, alone: bool) -> bool {
        let taken = match (self.locks.get(key), alone) {
            (None, true) => Lock::Alone,
            (None, false) => Lock::Shared(1),
            (Some(Lock::Shared(others)), false) => Lock::Shared(others + 1),
            _ => return false,
        };
        self.locks.insert(key.to_owned(), taken);
        true
    }

    /// Frees one hold of the lock `key`.
    fn free(&mut self, key: &str) {
        match self.locks.remove(key) {
            Some(Lock::Shared(others)) if others > 1 => {
                self.locks.insert(key.to_owned(), Lock::Shared(others - 1));
            }
            _ => {}
        }
    }
}

impl Database for Server {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let inner = self.engine.connect(location)?;
        Ok(Box::new(Session::new(self.clone(), inner)))
    }

    fn connect_own(&self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let inner = self.engine.connect_own()?;
        Ok(Box::new(Session::new(self.clone(), inner)))
    }
}

/// A failure with the words `detail`.
fn failed(detail: &str) -> PortError {
    PortError::Failed(Message::said(detail))
}
