//! Fixture crate `mergus-adapter`: the contract, and a catalog path it must not write.

/// The storage adapter contract.
pub trait StorageAdapter {}

/// An adapter writes storage, never catalog documents.
pub const MANIFESTS: &str = "manifests/";
