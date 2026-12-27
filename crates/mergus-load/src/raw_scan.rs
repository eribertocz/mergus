//! The bytes a run scans: the sizes of the DuckLake files of the raw tables its computed
//! steps read, at the snapshot of raw the segments read (MG-REQ-0718.2).

use mergus_adapter_ducklake::{DuckLakeError, Zone, file_bytes};
use mergus_contracts::Told;

use mergus_plan::StepFailure;
use mergus_ports::{Database, DatabaseLocation, DuckLakeAccess, PortError, message};

use crate::raw_open::attach_kind;
use crate::{BytesScanned, RAW_ALIAS, RawError, SqlCatalog};

/// Measures, once the extractions ran, the bytes of the files of `tables` of `raw`, each
/// `raw.<table>`, at the snapshot the segments read: a session of `database` attaches `raw`
/// encrypted and read-only and sums them from the catalog's metadata. Raw without a
/// snapshot holds no file, and a table it does not hold counts 0. A failure names the
/// catalog by [`SqlCatalog::name`], never by its resolved connection.
#[must_use]
pub fn measure_raw<'a>(
    database: &'a dyn Database,
    raw: SqlCatalog,
    tables: Vec<String>,
) -> BytesScanned<'a> {
    Box::new(move |snapshot| {
        let Some(snapshot) = snapshot.filter(|_| !tables.is_empty()) else {
            return Ok(0);
        };
        let failure = |error: RawError| StepFailure {
            name: RAW_ALIAS.to_owned(),
            code: error.code(),
            message: raw.redact(&error.text()),
        };
        let port = |error: PortError| match error {
            PortError::UnencryptedCatalog { .. } => RawError::UnencryptedCatalog {
                zone: Zone::Raw,
                catalog: raw.name.clone(),
            },
            other => {
                let message = message!(
                    "load-raw-not-attached",
                    catalog = &raw.name,
                    kind = attach_kind(&other)
                );
                RawError::Storage(DuckLakeError::Port(PortError::Failed(message)).into())
            }
        };
        let access = DuckLakeAccess {
            read_only: true,
            snapshot: None,
        };
        let mut session = database
            .connect(&DatabaseLocation::InMemory)
            .map_err(|error| failure(port(error)))?;
        session
            .attach_ducklake_encrypted(&raw.catalog, &access)
            .map_err(|error| failure(port(error)))?;
        let mut total: u64 = 0;
        for table in &tables {
            let name = in_catalog(table);
            let bytes = file_bytes(session.as_mut(), &raw.catalog.alias, name, snapshot)
                .map_err(|error| failure(RawError::Storage(error)))?;
            total = total.saturating_add(bytes);
        }
        Ok(total)
    })
}

/// The name of the raw table `name`, `raw.<table>`, in the raw catalog.
fn in_catalog(name: &str) -> &str {
    name.strip_prefix(RAW_ALIAS)
        .and_then(|rest| rest.strip_prefix('.'))
        .unwrap_or(name)
}
