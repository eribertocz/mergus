//! The size of the files of a table, for the run limit on bytes scanned (MG-REQ-0718.2).

use crate::{AdapterError, VersionRef};

/// Measures the files a storage holds for a table, from its metadata, without reading the
/// data. It is not one of the six operations of [`StorageAdapter`](crate::StorageAdapter)
/// (MG-REQ-0285): a run asks it only to check its limit on bytes scanned (MG-REQ-0718.2).
///
/// ```
/// use std::collections::BTreeMap;
///
/// use mergus_adapter::{AdapterError, FileSizes, VersionRef};
///
/// /// The bytes of the files of each table, the same at every version.
/// struct Sizes(BTreeMap<String, u64>);
///
/// impl FileSizes for Sizes {
///     fn file_bytes(&self, table: &str, _version: &VersionRef) -> Result<u64, AdapterError> {
///         Ok(self.0.get(table).copied().unwrap_or(0))
///     }
/// }
///
/// let sizes = Sizes(BTreeMap::from([("orders".to_owned(), 512)]));
/// let version = VersionRef::new("1");
/// assert_eq!(sizes.file_bytes("orders", &version)?, 512);
/// assert_eq!(sizes.file_bytes("absent", &version)?, 0);
/// # Ok::<(), AdapterError>(())
/// ```
pub trait FileSizes {
    /// Returns the total size in bytes of the files a reader of `table` at `version` reads:
    /// 0 when the storage holds no table `table`.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::VersionUnavailable`] when `table` cannot be read at
    /// `version`, and [`AdapterError::Storage`] when the metadata cannot be read.
    fn file_bytes(&self, table: &str, version: &VersionRef) -> Result<u64, AdapterError>;
}
