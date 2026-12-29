//! What a move writes and renames on each side, in the order that lets it stop at any step
//! (MG-REQ-0535.3).

use std::path::{Path, PathBuf};

use mergus_contracts::text;
use mergus_ops::OpsPlace;
use mergus_ports::{Database, FileSystem, PortError, quote_literal, sql};

use super::place::{OPERATIONS, STORE, Side};
use super::query::{has_mark, has_schema, holds, run, texts};
use super::{MoveError, failed, schema};

/// The end of the name of a file that a move is writing.
const COPYING: &str = "copying.sqlite";

impl Side {
    /// The place a move writes to until its copy is whole: the schemas themselves, with a comment
    /// that says that they are not in use, or files beside the ones they will be.
    pub(super) fn begin(
        &self,
        database: &dyn Database,
        files: &dyn FileSystem,
        mark: &str,
    ) -> Result<Self, MoveError> {
        if self.connection()?.is_some() {
            return self.begin_in_postgresql(database, mark);
        }
        self.begin_in_sqlite(files, mark)
    }

    fn begin_in_postgresql(&self, database: &dyn Database, mark: &str) -> Result<Self, MoveError> {
        let mut server = self.server(database)?;
        for name in [STORE, OPERATIONS] {
            let marked = has_mark(server.as_mut(), name, mark)?;
            let (of, comment) = (schema(name), quote_literal(mark));
            // Only what a move of this project left is dropped with all it holds. PostgreSQL
            // refuses to drop another schema that holds something (MG-REQ-0018.3).
            let drop = if marked {
                sql!("DROP SCHEMA IF EXISTS {of} CASCADE", of)
            } else {
                sql!("DROP SCHEMA IF EXISTS {of} RESTRICT", of)
            };
            if let Err(error) = run(server.as_mut(), &drop) {
                if !marked && holds(server.as_mut(), name)? {
                    return Err(MoveError::NotEmpty {
                        place: self.store.name.clone(),
                    });
                }
                return Err(error);
            }
            for statement in [
                sql!("CREATE SCHEMA {of}", of),
                sql!("COMMENT ON SCHEMA {of} IS {comment}", of, comment),
            ] {
                run(server.as_mut(), &statement)?;
            }
        }
        Ok(self.clone())
    }

    fn begin_in_sqlite(&self, files: &dyn FileSystem, mark: &str) -> Result<Self, MoveError> {
        let making = || text!("upkeep-move-to-make");
        for file in self.sqlite_files() {
            if let Some(folder) = file.parent() {
                files.create_dir_all(folder).map_err(failed(making()))?;
            }
        }
        if let Some(marker) = self.marker() {
            files
                .write(&marker, mark.as_bytes())
                .map_err(failed(making()))?;
        }
        for file in self.sqlite_files() {
            let copy = with_companions(&file.with_extension(COPYING));
            for left in copy.into_iter().chain(with_companions(&file)) {
                match files.remove_file(&left) {
                    Ok(()) | Err(PortError::NotFound(_)) => {}
                    Err(error) => return Err(failed(making())(error)),
                }
            }
        }
        let mut copying = self.clone();
        if let Some(file) = self.store.catalog.sqlite() {
            let file = Path::new(file).with_extension(COPYING);
            copying.store.catalog.metadata = format!("sqlite:{}", file.display());
        }
        if let OpsPlace::Sqlite(file) = &self.operations.place {
            copying.operations.place = OpsPlace::Sqlite(file.with_extension(COPYING));
        }
        Ok(copying)
    }

    /// Gives the whole copy its place `to`. It is still marked as one that no project uses.
    pub(super) fn settle(&self, to: &Self, files: &dyn FileSystem) -> Result<(), MoveError> {
        if self.connection()?.is_some() {
            return Ok(());
        }
        for (copy, file) in self.sqlite_files().iter().zip(to.sqlite_files()) {
            rename(files, copy, &file)?;
        }
        Ok(())
    }

    /// Says that a project uses it, once `project.toml` names it.
    pub(super) fn used(
        &self,
        database: &dyn Database,
        files: &dyn FileSystem,
    ) -> Result<(), MoveError> {
        if self.connection()?.is_some() {
            let mut server = self.server(database)?;
            for name in [STORE, OPERATIONS] {
                let name = schema(name);
                run(
                    server.as_mut(),
                    &sql!("COMMENT ON SCHEMA {name} IS NULL", name),
                )?;
            }
            return Ok(());
        }
        match self.marker().map(|marker| files.remove_file(&marker)) {
            None | Some(Ok(()) | Err(PortError::NotFound(_))) => Ok(()),
            Some(Err(error)) => Err(failed(text!("upkeep-move-to-make"))(error)),
        }
    }

    /// Renames both to say that they were before the other kind (MG-REQ-0535.5).
    pub(super) fn retire(
        &self,
        database: &dyn Database,
        files: &dyn FileSystem,
    ) -> Result<Vec<String>, MoveError> {
        let mut kept = Vec::new();
        if self.connection()?.is_some() {
            let mut server = self.server(database)?;
            for name in [STORE, OPERATIONS] {
                if !has_schema(server.as_mut(), name)? {
                    continue;
                }
                let mut former = format!("{name}_before_sqlite");
                let mut number = 1;
                while has_schema(server.as_mut(), &former)? {
                    number += 1;
                    former = format!("{name}_before_sqlite_{number}");
                }
                let (from, new) = (schema(name), schema(&former));
                run(
                    server.as_mut(),
                    &sql!("ALTER SCHEMA {from} RENAME TO {new}", from, new),
                )?;
                kept.push(format!("{}: {former}", self.store.name));
            }
            return Ok(kept);
        }
        for file in self.sqlite_files() {
            let mut former = file.with_extension("before-postgresql.sqlite");
            let mut number = 1;
            while files
                .exists(&former)
                .map_err(failed(text!("upkeep-move-to-rename")))?
            {
                number += 1;
                former = file.with_extension(format!("before-postgresql-{number}.sqlite"));
            }
            if !files.exists(&file).unwrap_or(true) {
                continue;
            }
            rename(files, &file, &former)?;
            kept.push(former.display().to_string());
        }
        Ok(kept)
    }

    /// The size in bytes of the former schemas in the PostgreSQL of this side, each with its name
    /// (MG-REQ-0535.5).
    ///
    /// # Errors
    ///
    /// Fails when the server cannot be asked.
    pub fn former_schemas(&self, database: &dyn Database) -> Result<Vec<(String, i64)>, MoveError> {
        let mut server = self.server(database)?;
        let query = sql!(
            "SELECT n.nspname || chr(10) || coalesce(sum(pg_total_relation_size(c.oid)), 0) \
             FROM pg_namespace n LEFT JOIN pg_class c ON c.relnamespace = n.oid AND c.relkind = 'r' \
             WHERE n.nspname LIKE 'warehouse\\_before\\_%' OR n.nspname LIKE 'operations\\_before\\_%' \
             GROUP BY n.nspname ORDER BY n.nspname"
        );
        let found = texts(
            server.as_mut(),
            &sql!("SELECT * FROM postgres_query('server', ?)"),
            &[query.as_str()],
        )?;
        Ok(found
            .iter()
            .filter_map(|line| line.split_once('\n'))
            .map(|(name, size)| (name.to_owned(), size.parse().unwrap_or_default()))
            .collect())
    }
}

/// `file` and what SQLite keeps beside it while it is open.
fn with_companions(file: &Path) -> [PathBuf; 3] {
    let beside = |end: &str| PathBuf::from(format!("{}{end}", file.display()));
    [file.to_path_buf(), beside("-wal"), beside("-shm")]
}

/// Renames a SQLite file, with what is beside it.
fn rename(files: &dyn FileSystem, from: &Path, to: &Path) -> Result<(), MoveError> {
    let doing = || text!("upkeep-move-to-rename");
    let pairs = with_companions(from).into_iter().zip(with_companions(to));
    // What is not yet in the file goes first: a file without it would lack its last rows.
    for (from, to) in pairs.rev() {
        if files.exists(&from).map_err(failed(doing()))? {
            files.rename(&from, &to).map_err(failed(doing()))?;
        }
    }
    Ok(())
}
