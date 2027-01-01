//! Another name for a table, whole or not at all (MG-REQ-0387.4, MG-REQ-0390): its files, and the
//! rows of a loaded one with those of its changes. A file of the project keeps both texts of each
//! file from before the first one changes until the last one did, so that a rename that stopped at
//! any step is ended by the next command: forward when the store has the new name, back when not.

mod told;

use std::path::{Path, PathBuf};

use arrow::array::AsArray as _;
use arrow::datatypes::Int64Type;
use mergus_adapter_ducklake::signature;
use mergus_contracts::{Text, Told, displayed, text};
use mergus_load::{RAW, SqlCatalog};
use mergus_ports::{
    Database, DatabaseConnection, DuckLakeAccess, FileSystem, PortError, SqlText, SqlValue, Writer,
    quote_qualified, sql,
};
use mergus_project::{CHANGES, Rename, comparable};
use serde_json::{Value, json};

pub use told::RenameTold;

/// The code of a table that keeps its name.
pub const NOT_RENAMED: &str = "MG-0320";

/// The file that keeps what a rename changes until it ended.
const RENAMING: &str = "mergus/operations/renaming.json";

/// The end of the name of a table while only the case of its name changes: the database takes the
/// two names for one.
const BETWEEN: &str = "__renaming";

/// Why a table keeps its name. Nothing changed.
#[derive(Debug, thiserror::Error)]
pub enum RenamingError {
    /// The store has a table of the new name, which no file of the project says.
    Taken {
        /// The name.
        name: String,
    },
    /// The copy has not the same rows.
    Differs {
        /// The table.
        name: String,
    },
    /// A file is not the one that the person was told of.
    Changed {
        /// Its path.
        path: String,
    },
    /// A step failed.
    Failed(#[from] PortError),
}

impl Told for RenamingError {
    fn text(&self) -> Text {
        match self {
            Self::Taken { name } => text!("upkeep-renaming-taken", name),
            Self::Differs { name } => text!("upkeep-renaming-differs", name),
            Self::Changed { path } => text!("upkeep-renaming-changed", path),
            Self::Failed(error) => {
                let error: Text = error.text();
                text!("upkeep-renaming-failed", error)
            }
        }
    }
}

displayed!(RenamingError);

/// The rows that a rename copies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowsCopied {
    /// Those of the table.
    pub rows: i64,
    /// Those of its changes.
    pub changes: i64,
}

/// A project whose tables take other names.
#[derive(Clone, Copy)]
pub struct Renaming<'a> {
    /// Its files.
    pub files: &'a dyn FileSystem,
    /// Its folder.
    pub root: &'a Path,
    /// Its store and the database that opens it; `None` when nothing was ever loaded.
    pub store: Option<(&'a dyn Database, &'a SqlCatalog)>,
}

impl Renaming<'_> {
    /// How many rows the loaded table `from` has to copy, once it is known that the store has none
    /// called `to` (MG-REQ-0390.2). Nothing is written.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read, and with [`RenamingError::Taken`].
    pub fn rows(&self, from: &str, to: &str) -> Result<RowsCopied, RenamingError> {
        let Some(mut store) = self.opened(true)? else {
            return Ok(RowsCopied::default());
        };
        let mut found = [0, 0];
        for (rows, (old, new)) in found.iter_mut().zip(tables(from, to)) {
            if comparable(old.as_str()) != comparable(new.as_str()) && store.has(&new)? {
                return Err(RenamingError::Taken { name: raw(&new) });
            }
            if store.has(&old)? {
                let old = store.table(&old);
                *rows = store.number(&sql!("SELECT count(*) FROM {old}", old), &[])?;
            }
        }
        let [rows, changes] = found;
        Ok(RowsCopied { rows, changes })
    }

    /// Gives the table `from` the name `to`: copies its rows when it is `loaded`, checks that the
    /// copy has the same ones and drops the former table, writes the files of `rename`, and only
    /// then commits.
    ///
    /// # Errors
    ///
    /// Fails when a step does; nothing changed then. When not even that can be made sure of, the
    /// next command does ([`Renaming::settle`]).
    pub fn apply(
        &self,
        (from, to): (&str, &str),
        rename: &Rename,
        loaded: bool,
    ) -> Result<(), RenamingError> {
        for file in &rename.files {
            if self.read(&file.path)?.as_ref() != Some(&file.before) {
                let path = file.path.clone();
                return Err(RenamingError::Changed { path });
            }
        }
        let mut store = if loaded { self.opened(false)? } else { None };
        let mut moved = None;
        if let Some(store) = &mut store {
            store.run(&sql!("BEGIN TRANSACTION"))?;
            store.sign(&raw(table(from)), &raw(table(to)))?;
            for (old, new) in tables(from, to) {
                if store.renamed(&old, &new)? {
                    moved = Some(new);
                }
            }
        }
        self.keep(rename, moved.as_deref())?;
        let done = rename
            .files
            .iter()
            .try_for_each(|file| self.written(&file.path, &file.to, &file.text))
            .and_then(|()| store.map_or(Ok(()), |mut store| store.run(&sql!("COMMIT"))));
        let settled = self.settle();
        done.map_err(RenamingError::Failed)?;
        settled.map(|_| ())
    }

    /// Ends a rename that stopped, and says whether there was one. A file that somebody changed
    /// since is left as it is.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read or a file cannot be written: it is tried again by the
    /// next command.
    pub fn settle(&self) -> Result<bool, RenamingError> {
        let journal = self.root.join(RENAMING);
        let kept = match self.files.read(&journal) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            Err(PortError::NotFound(_)) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let files = Kept::all(&kept);
        let forward = match (kept["store"].as_str(), self.opened(true)?) {
            (Some(new), Some(mut store)) => store.has(new)?,
            (Some(_), None) => false,
            (None, _) => files.iter().all(|file| file.is_done(self)),
        };
        for file in &files {
            if forward {
                self.moved((&file.path, &file.before), (&file.to, &file.text))?;
            } else {
                self.moved((&file.to, &file.text), (&file.path, &file.before))?;
            }
        }
        self.files.remove_file(&journal)?;
        Ok(true)
    }

    /// Keeps both texts of each file of `rename`, and `moved`, the table that the store will have,
    /// in a file that is whole or is not there.
    fn keep(&self, rename: &Rename, moved: Option<&str>) -> Result<(), RenamingError> {
        let files = rename.files.iter().map(|file| {
            json!({ "path": file.path, "to": file.to, "before": file.before, "text": file.text })
        });
        let text = json!({ "store": moved, "files": files.collect::<Vec<_>>() }).to_string();
        let path = self.root.join(RENAMING);
        self.files
            .create_dir_all(path.parent().unwrap_or(self.root))?;
        Ok(self.whole(&path, &text)?)
    }

    /// Makes of the file `from`, which has the first text, the file `to` with the second one. One
    /// that has another text, or is already made, stays.
    fn moved(
        &self,
        (from, old): (&str, &str),
        (to, new): (&str, &str),
    ) -> Result<(), RenamingError> {
        let there = self.read(from)?;
        if there.as_deref() == Some(old)
            || (from != to && there.is_none() && self.read(to)?.is_none())
        {
            self.written(from, to, new)?;
        }
        Ok(())
    }

    /// The text of the file at `path`; `None` when there is none.
    fn read(&self, path: &str) -> Result<Option<String>, PortError> {
        match self.files.read(&self.path(path)) {
            Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Writes `text` in the file `to` in place of the file `from`, which goes first: a file system
    /// may take their names for one.
    fn written(&self, from: &str, to: &str, text: &str) -> Result<(), PortError> {
        if from != to {
            match self.files.remove_file(&self.path(from)) {
                Ok(()) | Err(PortError::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        self.whole(&self.path(to), text)
    }

    /// Writes `text` in the file `path`, whole or not at all.
    fn whole(&self, path: &Path, text: &str) -> Result<(), PortError> {
        let mut new = path.as_os_str().to_owned();
        new.push(".new");
        let new = PathBuf::from(new);
        self.files.write(&new, text.as_bytes())?;
        self.files.sync_file(&new)?;
        self.files.rename(&new, path)
    }

    /// The path of the file `relative` of the project, which `/` separates.
    fn path(&self, relative: &str) -> PathBuf {
        let parts = relative.split('/');
        parts.fold(self.root.to_path_buf(), |path, part| path.join(part))
    }

    /// The store, opened.
    fn opened(&self, read_only: bool) -> Result<Option<Store>, PortError> {
        let Some((database, store)) = self.store else {
            return Ok(None);
        };
        let mut session = database.connect_own()?;
        let access = DuckLakeAccess {
            read_only,
            snapshot: None,
        };
        session.attach_ducklake(&store.catalog, &access)?;
        Ok(Some(Store {
            session,
            alias: store.catalog.alias.clone(),
            writer: store.catalog.writer.clone(),
        }))
    }
}

/// A file of a rename that may have stopped.
struct Kept {
    path: String,
    to: String,
    before: String,
    text: String,
}

impl Kept {
    /// Those that `kept` names.
    fn all(kept: &Value) -> Vec<Self> {
        let files = kept["files"].as_array().into_iter().flatten();
        let files = files.map(|file| {
            let text = |key: &str| file[key].as_str().unwrap_or_default().to_owned();
            Self {
                path: text("path"),
                to: text("to"),
                before: text("before"),
                text: text("text"),
            }
        });
        files.collect()
    }

    /// Whether it has its new text, or one that somebody wrote after it.
    fn is_done(&self, of: &Renaming<'_>) -> bool {
        let there = of.read(&self.to).ok().flatten();
        there.is_some_and(|there| self.path != self.to || there != self.before)
    }
}

/// The name of the table `raw.<table>` in its schema.
fn table(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(_, table)| table)
}

/// The name of the table `table` of the schema of loaded tables.
fn raw(table: &str) -> String {
    format!("{RAW}.{table}")
}

/// The former and the new name, in the schema of loaded tables, of a table and of its changes.
fn tables(from: &str, to: &str) -> [(String, String); 2] {
    let (from, to) = (table(from), table(to));
    ["", CHANGES].map(|end| (format!("{from}{end}"), format!("{to}{end}")))
}

/// The store of the project, open.
struct Store {
    session: Box<dyn DatabaseConnection>,
    alias: String,
    writer: Option<Writer>,
}

impl Store {
    /// The loaded table `name`, quoted.
    fn table(&self, name: &str) -> SqlText {
        quote_qualified(&[&self.alias, RAW, name])
    }

    /// Says in the version of the open transaction who asked for the rename (MG-REQ-0552.1).
    fn sign(&mut self, from: &str, to: &str) -> Result<(), PortError> {
        let Some(writer) = &self.writer else {
            return Ok(());
        };
        let (sign, values) = signature(&self.alias, writer, &format!("rename of {from} to {to}"));
        self.session.execute(&sign, &values).map(|_| ())
    }

    fn run(&mut self, statement: &SqlText) -> Result<(), PortError> {
        self.session.execute(statement, &[]).map(|_| ())
    }

    /// The number that `query` gives.
    fn number(&mut self, query: &SqlText, values: &[SqlValue]) -> Result<i64, PortError> {
        let batches = self.session.query_arrow(query, values)?;
        let mut numbers = batches
            .iter()
            .filter_map(|batch| batch.column(0).as_primitive_opt::<Int64Type>())
            .flat_map(|column| column.iter().flatten());
        Ok(numbers.next().unwrap_or_default())
    }

    /// Whether it has the loaded table `name`, written so.
    fn has(&mut self, name: &str) -> Result<bool, PortError> {
        let query = sql!(
            "SELECT count(*) FROM duckdb_tables() \
             WHERE database_name = ? AND schema_name = ? AND table_name = ?"
        );
        let values = [self.alias.as_str(), RAW, name].map(|it| SqlValue::Text(it.to_owned()));
        Ok(self.number(&query, &values)? > 0)
    }

    /// Puts the rows of `old` in the new table `new`, in the open transaction; `false` when `old`
    /// is not there.
    fn renamed(&mut self, old: &str, new: &str) -> Result<bool, RenamingError> {
        if !self.has(old)? {
            return Ok(false);
        }
        if comparable(old) == comparable(new) {
            let between = format!("{old}{BETWEEN}");
            self.copied(old, &between)?;
            self.copied(&between, new)?;
        } else {
            self.copied(old, new)?;
        }
        Ok(true)
    }

    /// Copies `old` to `new`, checks that both have the same rows and drops `old`.
    fn copied(&mut self, old: &str, new: &str) -> Result<(), RenamingError> {
        let (from, to) = (self.table(old), self.table(new));
        self.run(&sql!("CREATE TABLE {to} AS SELECT * FROM {from}", to, from))?;
        let differs = sql!(
            "SELECT count(*) FROM ((SELECT * FROM {from} EXCEPT ALL SELECT * FROM {to}) \
             UNION ALL (SELECT * FROM {to} EXCEPT ALL SELECT * FROM {from}))",
            from,
            to
        );
        if self.number(&differs, &[])? != 0 {
            return Err(RenamingError::Differs { name: raw(new) });
        }
        Ok(self.run(&sql!("DROP TABLE {from}", from))?)
    }
}
