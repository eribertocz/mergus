//! The lock of a session that runs project text (MG-REQ-0134): its own temporary directory,
//! what it may still reach, external access off and the configuration locked; and the
//! refusals of the locked session, told apart from DuckDB's other errors.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use duckdb::Connection;

use super::failed;
use crate::{PortError, RefusedAccess, SessionLock, SqlText, sql};

/// The number of the next locked session of this process, which names its temporary
/// directory.
static NEXT_SESSION: AtomicU64 = AtomicU64::new(0);

/// Turns external access off and locks the configuration.
pub(super) const LOCK: SqlText =
    sql!("SET enable_external_access = false; SET lock_configuration = true");

/// Locks `connection` as [`crate::DatabaseConnection::lock`] says, its temporary directory
/// a new directory inside `spill` when there is one.
pub(super) fn lock(
    connection: &Connection,
    spill: Option<&Path>,
    lock: &SessionLock,
) -> Result<(), PortError> {
    if let Some(spill) = spill {
        let number = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        let own = spill.join(format!("session-{}-{number}", std::process::id()));
        let own = own.to_str().ok_or_else(|| {
            PortError::Failed(format!(
                "the temporary directory `{}` is not valid Unicode",
                own.display()
            ))
        })?;
        connection
            .execute(sql!("SET temp_directory = ?").as_str(), [own])
            .map_err(failed)?;
    }
    allow(connection, &sql!("allowed_paths"), &lock.allowed_paths)?;
    allow(
        connection,
        &sql!("allowed_directories"),
        &lock.allowed_directories,
    )?;
    connection.execute_batch(LOCK.as_str()).map_err(failed)
}

/// Sets the list setting `setting`, one of DuckDB's, to `values`, each bound.
fn allow(connection: &Connection, setting: &SqlText, values: &[String]) -> Result<(), PortError> {
    if values.is_empty() {
        return Ok(());
    }
    let placeholders = SqlText::placeholders(values.len());
    let set = sql!("SET {setting} = [{placeholders}]", setting, placeholders);
    connection
        .execute(set.as_str(), duckdb::params_from_iter(values))
        .map(|_| ())
        .map_err(failed)
}

/// The end of DuckDB's refusal to change a setting once the configuration is locked.
const LOCKED: &str = "the configuration has been locked";

/// Returns `convert(error)`, or, on a locked session, [`PortError::LockRefused`] when
/// `error` is the lock's refusal: a Permission Error, or an Invalid Input Error whose text
/// ends with "the configuration has been locked" (MG-REQ-0134.1).
pub(super) fn checked(
    locked: bool,
    convert: fn(duckdb::Error) -> PortError,
) -> impl Fn(duckdb::Error) -> PortError {
    move |error| match refused_access(locked, &error.to_string()) {
        Some(access) => PortError::LockRefused { access },
        None => convert(error),
    }
}

/// The kind of access DuckDB's message `text` says a locked session refused; `None` when
/// the session is not `locked` or `text` is not such a refusal.
pub(super) fn refused_access(locked: bool, text: &str) -> Option<RefusedAccess> {
    if !locked {
        return None;
    }
    // DuckDB may quote the statement after its message.
    let message = text.split("\n\nLINE ").next().unwrap_or(text).trim_end();
    if message.starts_with("Invalid Input Error: ") && message.ends_with(LOCKED) {
        return Some(RefusedAccess::Setting);
    }
    let permission = message.strip_prefix("Permission Error: ")?;
    let words = permission.to_lowercase();
    let quoted = permission.split('"').nth(1).unwrap_or_default();
    let access = if words.contains("extensions") && !words.starts_with("cannot access") {
        RefusedAccess::Load
    } else if words.starts_with("cannot access directory") && quoted.contains("extensions") {
        RefusedAccess::Install
    } else if words.contains("attach") {
        RefusedAccess::Attach
    } else if quoted.contains("://") {
        RefusedAccess::Url
    } else {
        RefusedAccess::File
    };
    Some(access)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::refused_access;
    use crate::real::RealDatabase;
    use crate::{
        Database, DatabaseConnection, DatabaseLocation, PortError, RefusedAccess, SessionLock,
        SqlText, SqlValue, sql,
    };

    /// A new, empty directory under the system's temporary directory.
    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mergus-locked-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The access the locked `session` refused `sql`, which must fail.
    fn refused(session: &mut dyn DatabaseConnection, sql: &SqlText) -> RefusedAccess {
        match session.execute(sql, &[]) {
            Err(PortError::LockRefused { access }) => access,
            other => panic!("`{sql}` gave {other:?}"),
        }
    }

    /// The one text value of `sql` on `session`.
    fn text(session: &mut dyn DatabaseConnection, sql: &SqlText) -> String {
        let batches = session.query_arrow(sql, &[]).unwrap();
        let column = arrow::array::cast::as_string_array(batches[0].column(0));
        column.value(0).to_owned()
    }

    /// Writes a one-row Parquet file at each of `paths`.
    fn parquet(dir: &Path, paths: &[&str]) {
        let mut writer = RealDatabase::new(&dir.join("cache"))
            .connect(&DatabaseLocation::InMemory)
            .unwrap();
        for path in paths {
            let copy = sql!("COPY (SELECT 1 AS a) TO ? (FORMAT parquet)");
            let path = SqlValue::Text((*path).to_owned());
            writer.execute(&copy, &[path]).unwrap();
        }
    }

    /// The access the locked `session` refused `sql` with `param` bound.
    fn refused_with(
        session: &mut dyn DatabaseConnection,
        sql: &SqlText,
        param: &str,
    ) -> RefusedAccess {
        match session.execute(sql, &[SqlValue::Text(param.to_owned())]) {
            Err(PortError::LockRefused { access }) => access,
            other => panic!("`{sql}` with `{param}` gave {other:?}"),
        }
    }

    /// Every kind of access the locked `session` refuses, with none of DuckDB's text.
    fn refuses_the_rest(session: &mut dyn DatabaseConnection, other: &str) {
        let read = sql!("SELECT * FROM read_parquet(?)");
        assert_eq!(refused_with(session, &read, other), RefusedAccess::File);
        let copy = sql!("COPY (SELECT 1) TO ?");
        assert_eq!(
            refused_with(session, &copy, "/nonexistent/out.csv"),
            RefusedAccess::File
        );
        let url = "https://example.com/x.parquet";
        assert_eq!(refused_with(session, &read, url), RefusedAccess::Url);
        let s3 = "s3://bucket/x.parquet";
        assert_eq!(refused_with(session, &read, s3), RefusedAccess::Url);
        let attach = sql!("ATTACH ? AS other");
        let file = "/nonexistent/other.duckdb";
        assert_eq!(refused_with(session, &attach, file), RefusedAccess::File);
        assert_eq!(
            refused(session, &sql!("INSTALL json")),
            RefusedAccess::Install
        );
        let load = sql!("LOAD '/nonexistent/x.duckdb_extension'");
        assert_eq!(refused(session, &load), RefusedAccess::Load);
        for set in [
            sql!("SET threads = 1"),
            sql!("SET enable_external_access = true"),
            sql!("SET lock_configuration = false"),
            sql!("RESET allowed_paths"),
            sql!("PRAGMA enable_profiling"),
        ] {
            assert_eq!(refused(session, &set), RefusedAccess::Setting, "{set}");
        }
        let params = [SqlValue::Text(other.to_owned())];
        let error = session.execute(&read, &params).unwrap_err().to_string();
        assert!(
            !error.contains("other.parquet") && !error.contains("Permission"),
            "{error}"
        );
        // An error that is not the lock's is not a refusal.
        let missing = session.execute(&sql!("SELECT * FROM no_such_table"), &[]);
        assert!(matches!(missing, Err(PortError::Failed(_))), "{missing:?}");
    }

    #[test]
    fn mg_req_0134_locked_session_refuses_project_access() {
        let dir = scratch();
        let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
        std::fs::create_dir_all(dir.join("lake")).unwrap();
        let lake = format!("{}/", path("lake"));
        let in_lake = format!("{lake}data.parquet");
        let (allowed, other) = (path("allowed.parquet"), path("other.parquet"));
        parquet(&dir, &[&allowed, &other, &in_lake]);

        let spill = dir.join("spill");
        let database = RealDatabase::new(&dir.join("cache")).spilling_into(&spill);
        let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
        let lock = SessionLock {
            allowed_paths: vec![allowed.clone()],
            allowed_directories: vec![lake],
        };
        session.lock(&lock).unwrap();
        // What the lock allows is read.
        let read = sql!("SELECT * FROM read_parquet(?)");
        for file in [allowed, in_lake] {
            session.query_arrow(&read, &[SqlValue::Text(file)]).unwrap();
        }
        refuses_the_rest(session.as_mut(), &other);

        // Its temporary directory is its own, inside the spill directory.
        let setting = sql!("SELECT current_setting('temp_directory')::VARCHAR");
        let temp = text(session.as_mut(), &setting);
        assert_eq!(Path::new(&temp).parent(), Some(spill.as_path()));
        let mut second = database.connect(&DatabaseLocation::InMemory).unwrap();
        second.lock(&SessionLock::default()).unwrap();
        assert_ne!(text(second.as_mut(), &setting), temp);
    }

    #[test]
    fn only_a_locked_session_refuses() {
        let permission = "Permission Error: Cannot access file \"/a\" - disabled by configuration";
        assert_eq!(refused_access(false, permission), None);
        assert_eq!(refused_access(true, permission), Some(RefusedAccess::File));
        let other = "Invalid Input Error: Cannot change option - something else";
        assert_eq!(refused_access(true, other), None);
        assert_eq!(refused_access(true, "Catalog Error: no table"), None);
    }
}
