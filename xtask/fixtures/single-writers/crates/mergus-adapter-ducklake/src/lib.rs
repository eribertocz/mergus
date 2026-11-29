//! Fixture crate `mergus-adapter-ducklake`: an adapter may write storage.

/// The adapter.
pub struct DuckLake;

impl StorageAdapter for DuckLake {}
