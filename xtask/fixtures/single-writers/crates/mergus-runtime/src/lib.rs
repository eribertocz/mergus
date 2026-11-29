//! Fixture crate `mergus-runtime`: it writes storage itself.

/// Storage written outside the adapter crates.
pub struct Direct;

impl mergus_adapter::StorageAdapter for Direct {}
