//! The DuckDB instances of the sessions that run only SQL of Mergus. DuckDB checks the signature
//! of an extension each time an instance loads it, which reads all of its file (MG-REQ-0194): an
//! instance that has it loaded, and nothing else, serves the next session too.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use duckdb::Connection;

use super::{RealDatabase, failed, zones};
use crate::{PortError, SessionLimit, SqlText, quote_identifier, sql};

/// How many instances wait for a session. A command seldom has more sessions open at once.
const WAITING: usize = 4;

/// The databases that sessions attached. That of the metadata of a DuckLake goes with it.
const ATTACHED: SqlText = sql!(
    "SELECT database_name FROM duckdb_databases() \
     WHERE NOT internal AND database_name <> 'memory' \
     ORDER BY starts_with(database_name, '__ducklake_metadata_')"
);

/// Whether nothing that a session made is left in an instance, beside what [`changes`] finds. A
/// locked one stays locked.
const EMPTY: SqlText = sql!(
    "SELECT NOT current_setting('lock_configuration') \
     AND NOT EXISTS (FROM duckdb_databases() WHERE NOT internal AND database_name <> 'memory') \
     AND NOT EXISTS (FROM duckdb_schemas() WHERE NOT internal AND schema_name <> 'main') \
     AND NOT EXISTS (FROM duckdb_tables() WHERE NOT internal) \
     AND NOT EXISTS (FROM duckdb_views() WHERE NOT internal) \
     AND NOT EXISTS (FROM duckdb_sequences()) \
     AND NOT EXISTS (FROM duckdb_types() WHERE NOT internal)"
);

/// The first words of the statements that change what an instance does.
const CHANGING: [&str; 4] = ["set", "reset", "pragma", "call"];

/// The functions that a statement calls and that change only an attached database.
const OUTSIDE: [&str; 2] = ["call ducklake_", "call postgres_"];

/// The words of the statements that make a function or a secret. DuckDB needs 12 ms to list its
/// functions, more than all the rest of a use.
const MAKING: [&str; 3] = ["macro", "function", "secret"];

/// Whether `sql` may change a setting of its instance, or make a function or a secret in it.
fn changes(sql: &SqlText) -> bool {
    let sql = sql.as_str().to_ascii_lowercase();
    let changing = |statement: &str| {
        let word = statement.split(|next: char| !next.is_alphanumeric() && next != '_');
        word.take(1).any(|word| CHANGING.contains(&word))
            && !OUTSIDE.iter().any(|start| statement.starts_with(start))
    };
    MAKING.iter().any(|word| sql.contains(word))
        || sql.split(';').map(str::trim_start).any(changing)
}

/// The instances of a database that wait for a session.
#[derive(Clone, Debug, Default)]
pub(super) struct Kept(Arc<Mutex<Vec<Instance>>>);

/// An instance, held by a connection that runs nothing for a session.
#[derive(Debug)]
struct Instance {
    root: Connection,
    /// The settings it was opened with: another session needs the same ones.
    limit: Option<SessionLimit>,
    spill: Option<PathBuf>,
}

/// The use of an instance by a session and by those that share its database. When the last one is
/// gone, the instance waits again, or closes when the session left something in it.
#[derive(Debug)]
pub(super) struct Lease {
    instance: Mutex<Option<Instance>>,
    kept: Kept,
    /// Whether a session ran a statement after which no other one may have the instance.
    changed: AtomicBool,
}

impl Lease {
    /// Notes what a session is about to run.
    pub(super) fn runs(&self, sql: &SqlText) {
        if changes(sql) {
            self.changed.store(true, Ordering::Relaxed);
        }
    }
}

impl RealDatabase {
    /// A connection to an instance that no other session uses, and the lease that gives it back.
    pub(super) fn leased(&self) -> Result<(Connection, Lease), PortError> {
        let instance = match self.kept.take(self.limit, self.temp_directory.as_ref()) {
            Some(instance) => instance,
            None => {
                let root = Connection::open_in_memory_with_flags(self.config()?).map_err(failed)?;
                zones::in_utc(&root)?;
                Instance {
                    root,
                    limit: self.limit,
                    spill: self.temp_directory.clone(),
                }
            }
        };
        let connection = instance.root.try_clone().map_err(failed)?;
        let lease = Lease {
            instance: Mutex::new(Some(instance)),
            kept: self.kept.clone(),
            changed: AtomicBool::new(false),
        };
        Ok((connection, lease))
    }
}

impl Kept {
    /// An instance that waits, with these settings: one that has them, or one that takes them. One
    /// that has a limit or a folder of its own never loses it.
    fn take(&self, limit: Option<SessionLimit>, spill: Option<&PathBuf>) -> Option<Instance> {
        let mut found = {
            let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            let same = |it: &Instance| it.limit == limit && it.spill.as_ref() == spill;
            let free = |it: &Instance| {
                (it.limit == limit || it.limit.is_none())
                    && (it.spill.as_ref() == spill || it.spill.is_none())
            };
            let at = waiting.iter().position(same);
            let at = at.or_else(|| waiting.iter().position(free))?;
            waiting.swap_remove(at)
        };
        // One that refuses a setting closes, and a new one opens with it.
        found.set(limit, spill).ok()?;
        Some(found)
    }

    /// Lets `instance` wait for a session. The one that waited longest closes when they are many.
    fn wait(&self, instance: Instance) {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if waiting.len() >= WAITING {
            waiting.remove(0);
        }
        waiting.push(instance);
    }
}

#[cfg(test)]
impl Kept {
    /// How many instances wait.
    pub(super) fn waiting(&self) -> usize {
        self.0.lock().map_or(0, |waiting| waiting.len())
    }
}

impl Instance {
    /// Gives it the settings that it lacks. DuckDB refuses another folder once it spilled.
    fn set(
        &mut self,
        limit: Option<SessionLimit>,
        spill: Option<&PathBuf>,
    ) -> Result<(), PortError> {
        let set = |setting: SqlText, value: String| {
            let done = self.root.execute(setting.as_str(), [value]);
            done.map(|_| ()).map_err(failed)
        };
        if let Some(limit) = limit.filter(|_| self.limit != limit) {
            set(sql!("SET GLOBAL memory_limit = ?"), limit.memory())?;
            set(sql!("SET GLOBAL threads = ?"), limit.threads.to_string())?;
        }
        if let Some(folder) = spill.filter(|_| self.spill.as_ref() != spill) {
            set(
                sql!("SET GLOBAL temp_directory = ?"),
                folder.display().to_string(),
            )?;
        }
        self.limit = limit;
        self.spill = spill.cloned();
        Ok(())
    }

    /// Detaches what the sessions attached, so that no file stays open; whether nothing of them
    /// is left.
    fn emptied(&self) -> Result<bool, duckdb::Error> {
        let mut statement = self.root.prepare(ATTACHED.as_str())?;
        let attached: Vec<String> = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for name in attached {
            let name = quote_identifier(&name);
            let detach = sql!("DETACH DATABASE IF EXISTS {name}", name);
            self.root.execute_batch(detach.as_str())?;
        }
        self.root
            .query_row(EMPTY.as_str(), [], |row| row.get::<_, bool>(0))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let instance = self
            .instance
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        // One that a session changed, or that cannot be emptied, closes here with what it holds.
        let instance = instance.filter(|_| !*self.changed.get_mut());
        if let Some(instance) = instance.filter(|it| it.emptied().unwrap_or(false)) {
            self.kept.wait(instance);
        }
    }
}
