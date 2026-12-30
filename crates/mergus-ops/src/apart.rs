//! Operations of another state version, kept beside the new one so that who deleted what can
//! still be read (MG-REQ-0536.4).

use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_contracts::names::STATE_VERSION;
use mergus_ports::{
    Clock, Database, FileSystem, PortError, SqlText, SqlValue, message, quote_identifier, sql,
};
use mergus_security::line_hash;

use crate::audit::last_line;
use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::{OPERATIONS, OpsStore};

/// How many times the lock is tried, and the pause between two tries.
const TRIES: u32 = 500;
const PAUSE: Duration = Duration::from_millis(10);

/// The operations a new one follows.
pub(crate) struct Former {
    /// Its state version.
    pub(crate) version: u32,
    /// The hash of the last line of its audit log, `None` when it had none.
    pub(crate) last: Option<String>,
}

/// Renames operations of another state version as `operations.before-<version>`, and returns what
/// the new one says of it; `None` when another command did it meanwhile.
///
/// # Errors
///
/// Fails with [`OpsError::File`] when its file cannot be renamed, and with [`OpsError::Database`]
/// when it cannot be read or its schema cannot be renamed.
pub(crate) fn set_apart(
    (database, files, clock): (&dyn Database, &dyn FileSystem, &dyn Clock),
    settings: &OpsSettings,
) -> Result<Option<Former>, OpsError> {
    let Some(file) = settings.place.file() else {
        return schema_apart(database, settings);
    };
    let failed = |path: &Path| {
        let path = path.display().to_string();
        move |source| OpsError::File { path, source }
    };
    files
        .create_dir_all(&settings.work)
        .map_err(failed(&settings.work))?;
    let lock = settings.work.join("operations.lock");
    let mut held = files.lock(&lock).map_err(failed(&lock))?;
    for _ in 1..TRIES {
        if held.is_some() {
            break;
        }
        clock.sleep(PAUSE);
        held = files.lock(&lock).map_err(failed(&lock))?;
    }
    if held.is_none() {
        let source = PortError::Failed(message!("ops-kept-apart-by-another"));
        return Err(failed(file)(source));
    }
    let mut store = OpsStore::attach(database, settings, false)?;
    let Some(former) = former(&mut store)? else {
        return Ok(None);
    };
    // The last connection to a SQLite file leaves everything in it when it closes.
    drop(store);
    let kept = free(files, file, former.version).map_err(failed(file))?;
    files.rename(file, &kept).map_err(failed(file))?;
    Ok(Some(former))
}

/// What a new operations says of the one of `store`; `None` when `store` is of the version of the
/// binary or holds nothing.
fn former(store: &mut OpsStore) -> Result<Option<Former>, OpsError> {
    let Some(version) = store.state()?.filter(|found| *found != STATE_VERSION) else {
        return Ok(None);
    };
    // An audit log that this version cannot read has no last line to name.
    let last = last_line(store).ok().flatten();
    Ok(Some(Former {
        version,
        last: last.map(|(_, line)| line_hash(&line)),
    }))
}

/// The first free name for the former `file`.
fn free(files: &dyn FileSystem, file: &Path, version: u32) -> Result<PathBuf, PortError> {
    let mut number = 1;
    loop {
        let name = match number {
            1 => format!("{OPERATIONS}.before-{version}.sqlite"),
            _ => format!("{OPERATIONS}.before-{version}-{number}.sqlite"),
        };
        let kept = file.with_file_name(name);
        if !files.exists(&kept)? {
            return Ok(kept);
        }
        number += 1;
    }
}

/// The names of the schemas of the PostgreSQL database.
const SCHEMAS: SqlText = sql!(
    "SELECT * FROM postgres_query('operations', 'SELECT CAST(nspname AS text) FROM pg_namespace')"
);

/// Renames the schema of a former operations in PostgreSQL.
fn schema_apart(
    database: &dyn Database,
    settings: &OpsSettings,
) -> Result<Option<Former>, OpsError> {
    let mut store = OpsStore::attach(database, settings, false)?;
    let Some(former) = former(&mut store)? else {
        return Ok(None);
    };
    let schemas = store.texts(&SCHEMAS, &[])?;
    let mut name = format!("{OPERATIONS}_before_{}", former.version);
    let mut number = 1;
    while schemas.contains(&name) {
        number += 1;
        name = format!("{OPERATIONS}_before_{}_{number}", former.version);
    }
    let renamed = sql!(
        "ALTER SCHEMA {schema} RENAME TO {name}",
        schema = quote_identifier(OPERATIONS),
        name = quote_identifier(&name)
    );
    let rename = sql!("CALL postgres_execute('operations', ?)");
    let done = store.execute(&rename, &[SqlValue::Text(renamed.as_str().to_owned())]);
    if done.is_err() {
        // Another command renamed it meanwhile, or the user of the connection may not.
        let mut now = OpsStore::attach(database, settings, false)?;
        if now.state()?.is_none_or(|found| found == STATE_VERSION) {
            return Ok(None);
        }
    }
    done.map(|_| Some(former))
}
