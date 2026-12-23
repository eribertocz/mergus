//! What the tests on a real DuckLake raw share, those of `mergus-cycle` too: a load, a
//! directory, the clock, and whether an extension is missing.

use std::path::PathBuf;
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::DuckLakeError;
use mergus_load::{RawError, RawLoad};
use mergus_ports::real::{RealClock, RealFileSystem, RealRandom};
use mergus_ports::{Clock, FileSystem, PortError, Random, Timestamp};
use mergus_source::DeclaredTable;

/// The load of `app.orders` holding `rows`, each `(id, country)`.
#[cfg(test)]
pub(crate) fn orders(rows: &[(i64, &str)]) -> RawLoad {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("country", DataType::Utf8, false),
    ]));
    let ids: ArrayRef = Arc::new(Int64Array::from_iter_values(rows.iter().map(|row| row.0)));
    let countries: ArrayRef = Arc::new(StringArray::from_iter_values(rows.iter().map(|row| row.1)));
    RawLoad {
        source: "app".to_owned(),
        table: DeclaredTable {
            name: "orders".to_owned(),
            key: vec!["id".to_owned()],
            incremental: None,
        },
        load_id: format!("load-{}", rows.len()),
        extracted_at: Timestamp::from_unix_nanos(0),
        rows: vec![RecordBatch::try_new(Arc::clone(&schema), vec![ids, countries]).unwrap()],
        schema,
        deleted: Vec::new(),
    }
}

/// A new, empty directory under the target directory of the tests.
#[cfg(test)]
pub(crate) fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-raw-inputs-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
pub(crate) fn clock() -> Arc<dyn Clock> {
    Arc::new(RealClock::new())
}

/// Whether `error` says an extension is not cached and cannot be downloaded.
#[cfg(test)]
pub(crate) fn extension_unavailable(error: &RawError) -> bool {
    let RawError::Storage(AdapterError::Storage(inner)) = error else {
        return false;
    };
    matches!(
        inner.downcast_ref::<DuckLakeError>(),
        Some(DuckLakeError::Port(PortError::ExtensionUnavailable { .. }))
    )
}
