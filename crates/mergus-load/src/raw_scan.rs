//! The bytes a run scans: the sizes of the DuckLake files of the raw tables its computed
//! steps read, at the snapshot of raw the segments read (MG-REQ-0718.2).

use mergus_adapter_ducklake::file_bytes;
use mergus_ports::Database;

use crate::store_open::{raw_failure, read_store};
use crate::{BytesScanned, RawError, SqlCatalog};

/// Measures, once the extractions ran, the bytes of the files of `tables` of `store`, each
/// `raw.<table>`, at the snapshot the segments read: a session of `database` attaches it
/// read-only and sums them from the catalog's metadata. A store without a
/// snapshot holds no file, and a table it does not hold counts 0. A failure names the
/// catalog by [`SqlCatalog::name`], never by its resolved connection.
#[must_use]
pub fn measure_raw<'a>(
    database: &'a dyn Database,
    store: SqlCatalog,
    tables: Vec<String>,
) -> BytesScanned<'a> {
    Box::new(move |snapshot| {
        let Some(snapshot) = snapshot.filter(|_| !tables.is_empty()) else {
            return Ok(0);
        };
        let failure = |error: RawError| raw_failure(&store, &error);
        let mut session = read_store(database, &store).map_err(failure)?;
        let mut total: u64 = 0;
        for table in &tables {
            let bytes = file_bytes(session.as_mut(), &store.catalog, table, snapshot)
                .map_err(|error| failure(RawError::Storage(error)))?;
            total = total.saturating_add(bytes);
        }
        Ok(total)
    })
}
