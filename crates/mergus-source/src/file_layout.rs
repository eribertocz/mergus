//! The layout of a file checked before it is read: a JSON file's lines or array, and an
//! encrypted Parquet footer (MG-REQ-0454.2, MG-REQ-0454.3).

use std::io::{Read, Seek, SeekFrom};

use mergus_ports::{DatabaseConnection, FileSystem, Place, PortError, PortName};

use crate::file_read::{FileReadError, FileScan, read_error};
use crate::file_sql::source;

/// Whether the JSON file of `scan` holds one top-level array of objects: it is read as one
/// object per line when it can be, else as one array; any other layout is malformed
/// (MG-REQ-0454.2).
///
/// # Errors
///
/// Fails with [`FileReadError::Malformed`] when the file is neither.
pub fn json_layout(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
) -> Result<bool, FileReadError> {
    let mut first = None;
    for json_array in [false, true] {
        let scan = FileScan { json_array, ..scan };
        let (from, params) = source(scan, None, None);
        // sql: identifiers quoted by quote_identifier; the source binds every value
        let all = format!("SELECT * FROM {from}");
        match connection.describe(&all, &params) {
            Ok(_) => return Ok(json_array),
            Err(error) => {
                first.get_or_insert(error);
            }
        }
    }
    let error = first.unwrap_or_else(|| PortError::Failed("no JSON layout".to_owned()));
    Err(read_error(scan, error))
}

/// Fails with [`FileReadError::Encrypted`] when the Parquet file of `scan` ends with the
/// magic `PARE` of an encrypted footer (MG-REQ-0454.3), read through the read-only `open` of
/// `fs`.
///
/// # Errors
///
/// Fails with [`FileReadError::Port`] when the file cannot be read.
pub fn refuse_encrypted(fs: &dyn FileSystem, scan: FileScan<'_>) -> Result<(), FileReadError> {
    let mut reader = fs.open(scan.path).map_err(FileReadError::Port)?;
    let failed = |error: std::io::Error| {
        let shown = scan.path.display().to_string();
        FileReadError::Port(Place::new(PortName::FileSystem, "read", shown).io(&error))
    };
    let size = reader.seek(SeekFrom::End(0)).map_err(failed)?;
    if size < 4 {
        return Ok(());
    }
    reader.seek(SeekFrom::End(-4)).map_err(failed)?;
    let mut magic = [0_u8; 4];
    reader.read_exact(&mut magic).map_err(failed)?;
    if &magic == b"PARE" {
        return Err(FileReadError::Encrypted {
            file: scan.relative.to_owned(),
        });
    }
    Ok(())
}
