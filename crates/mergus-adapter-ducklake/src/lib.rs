//! DuckLake storage adapter.
//!
//! [`DuckLakeAdapter`] implements the `StorageAdapter` trait of `mergus-adapter` over one
//! DuckLake catalog, reached only through the `Database` port of `mergus-ports`
//! (MG-REQ-0194). Written rows stay outside the catalog until `commit` (MG-REQ-0286), and
//! `expire` never deletes a live snapshot or one inside the rollback window (MG-REQ-0288).
//! Its `FileSizes`, and [`file_bytes`] on a connection, read the size of a table's files at
//! a snapshot from the catalog's metadata, for the run limit on bytes scanned (MG-REQ-0718.2).
//! A [`DuckLakeSession`] attaches a catalog once, and the adapter and the readers of one
//! publication borrow its connection. [`IntermediateTables`] are the stored intermediates of a
//! raw catalog, in its schema `intermediate` (MG-REQ-0526).

#![forbid(unsafe_code)]

mod adapter;
mod error;
mod files;
mod intermediate;
mod read;
mod session;
mod snapshots;
mod sql;
mod stream;

pub use adapter::{DuckLakeAdapter, latest_snapshot};
pub use error::DuckLakeError;
pub use files::file_bytes;
pub use intermediate::{IntermediateTables, StoredRow};
pub use session::DuckLakeSession;
pub use sql::{in_utc, storage_type};
