//! The connection source files are read through (MG-REQ-0454): in memory, its external
//! access limited to one location and its configuration locked; and a database file opened
//! read-only.

use std::fs::OpenOptions;
use std::io::{self, Read};
use std::path::Path;

use duckdb::{AccessMode, Config, Connection};

use super::locked::LOCK;
use super::{failed, zones};
use crate::{Place, PortError, PortName, sql};

/// What every DuckDB file holds after its checksum of 8 bytes.
const MAGIC: &[u8] = b"DUCK";

/// The length of the checksum and [`MAGIC`].
const HEADER: u64 = 12;

/// Opens an in-memory connection with `config`, then sets `allowed_directories` to
/// `location`, turns external access off and locks the configuration, so that no statement
/// reads a file outside `location` or lifts the limit.
pub(super) fn limited(config: Config, location: &Path) -> Result<Connection, PortError> {
    let directory = location.to_str().ok_or_else(|| {
        PortError::Failed(format!(
            "the location `{}` is not valid Unicode",
            location.display()
        ))
    })?;
    let directory = format!("{}/", directory.trim_end_matches('/'));
    let connection = Connection::open_in_memory_with_flags(config).map_err(failed)?;
    zones::in_utc(&connection)?;
    connection
        .execute(
            sql!("SET allowed_directories = [?]").as_str(),
            [directory.as_str()],
        )
        .map_err(failed)?;
    connection.execute_batch(LOCK.as_str()).map_err(failed)?;
    Ok(connection)
}

/// The place of `operation` on `path`.
pub(super) fn place(operation: &'static str, path: &Path) -> Place {
    Place::new(PortName::Database, operation, path.display().to_string())
}

/// Opens the database file at `path` with `config`, creating it when it does not exist.
pub(super) fn read_write(config: Config, path: &Path) -> Result<Connection, PortError> {
    Connection::open_with_flags(path, config).map_err(|error| not_opened(path, true, &error))
}

/// Opens the database file at `path` read-only with `config`, never creating it.
pub(super) fn read_only(config: Config, path: &Path) -> Result<Connection, PortError> {
    let place = place("open", path);
    if !path
        .try_exists()
        .map_err(|error| place.clone().io(&error))?
    {
        return Err(PortError::NotFound(place));
    }
    let config = config.access_mode(AccessMode::ReadOnly).map_err(failed)?;
    Connection::open_with_flags(path, config).map_err(|error| {
        let message = error.to_string();
        // DuckDB refuses a file whose lock another process holds.
        if message.contains("Could not set lock") || message.contains("Conflicting lock") {
            PortError::Conflict(path.display().to_string())
        } else {
            not_opened(path, false, &error)
        }
    })
}

/// The failure of DuckDB to open the file at `path`. DuckDB gives only a text, so the kind is
/// the one the operating system and the header of the file give (MG-REQ-0153.1).
fn not_opened(path: &Path, writable: bool, error: &duckdb::Error) -> PortError {
    let place = place("open", path);
    match header(path, writable) {
        Err(cause) => place.io(&cause),
        Ok(Some(header)) if !header.ends_with(MAGIC) => {
            PortError::Undecodable(place.because("it is not a DuckDB database"))
        }
        Ok(_) => place.failed(format!("DuckDB failed: {error}")),
    }
}

/// The bytes of a DuckDB file up to the end of [`MAGIC`], fewer when the file is shorter;
/// `None` when the file does not exist and can be created.
fn header(path: &Path, writable: bool) -> io::Result<Option<Vec<u8>>> {
    match OpenOptions::new().read(true).write(writable).open(path) {
        Ok(file) => {
            let mut header = Vec::new();
            file.take(HEADER).read_to_end(&mut header)?;
            Ok(Some(header))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound && writable => {
            creatable(path).map(|()| None)
        }
        Err(error) => Err(error),
    }
}

/// Checks that a file can be created and written beside `path`, with one that is removed at
/// once.
fn creatable(path: &Path) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.probe", std::process::id()));
    let probe = path.with_file_name(name);
    let written = std::fs::write(&probe, MAGIC);
    let _ = std::fs::remove_file(&probe);
    written
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::ErrorKind;
    use std::path::PathBuf;

    use duckdb::Config;

    use super::{MAGIC, header, read_only, read_write};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("mergus-ports-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn mg_req_0153_the_header_tells_a_missing_file_from_one_to_create() {
        let dir = scratch("database-header");
        let missing = dir.join("missing.duckdb");
        assert_eq!(header(&missing, true).unwrap(), None);
        let kind = |path: &PathBuf, writable| header(path, writable).unwrap_err().kind();
        assert_eq!(kind(&missing, false), ErrorKind::NotFound);
        let orphan = dir.join("no").join("file.duckdb");
        assert_eq!(kind(&orphan, true), ErrorKind::NotFound);
        #[cfg(unix)]
        assert_eq!(kind(&dir, true), ErrorKind::IsADirectory);
        // Looking creates nothing.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let long = dir.join("long");
        fs::write(&long, b"checksumDUCK and more").unwrap();
        assert_eq!(header(&long, false).unwrap().unwrap(), b"checksumDUCK");
    }

    /// A DuckDB file that DuckDB refuses for another reason keeps DuckDB's words.
    #[test]
    fn mg_req_0153_a_damaged_database_has_no_kind() {
        let path = scratch("database-damaged").join("damaged.duckdb");
        let mut contents = [&[0_u8; 8], MAGIC].concat();
        contents.resize(16 * 1024, 7);
        fs::write(&path, contents).unwrap();
        for opened in [
            read_write(Config::default(), &path),
            read_only(Config::default(), &path),
        ] {
            let error = opened.unwrap_err();
            assert_eq!(error.code(), None, "{error}");
            assert!(error.to_string().contains("DuckDB failed: "), "{error}");
        }
    }
}
