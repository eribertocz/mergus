//! The `ObjectStore` port: S3-compatible and local object storage.

use crate::{PortError, message};

/// S3-compatible and local object storage, addressed by key.
pub trait ObjectStore: Send + Sync {
    /// Returns the bytes of the object `key`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the object does not exist, and with
    /// a [`PortError`] of its kind when the store fails.
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError>;

    /// Creates or replaces the object `key` with `bytes`.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the store fails.
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), PortError>;

    /// Creates or replaces the object `key` with `bytes` only when it holds exactly
    /// `expected`, or, with `None`, only when it does not exist: a put-if-absent or a
    /// put-if-match, decided and written in one step, so two writers never both succeed.
    ///
    /// The default fails: a store that does not implement it cannot write conditionally.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Conflict`] when the object is not as expected, which is left
    /// as it is, and with a [`PortError`] of its kind when the store fails.
    fn put_if(&self, key: &str, bytes: &[u8], expected: Option<&[u8]>) -> Result<(), PortError> {
        let _ = (bytes, expected);
        Err(PortError::Failed(message!(
            "ports-no-write-conditionally",
            key
        )))
    }

    /// Deletes the object `key`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the object does not exist, and with
    /// a [`PortError`] of its kind when the store fails.
    fn delete(&self, key: &str) -> Result<(), PortError>;

    /// Returns the keys that start with `prefix`, sorted.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the store fails.
    fn list(&self, prefix: &str) -> Result<Vec<String>, PortError>;
}
