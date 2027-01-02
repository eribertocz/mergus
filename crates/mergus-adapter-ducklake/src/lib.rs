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
//! store, in its schema `intermediate`.
//!
//! What a run publishes is one commit: [`Beside`] says what the next one writes beside the tables, the
//! stored results and the [`Publication`] of an environment, and a [`Left`] is one whose manifest
//! was not written yet (MG-REQ-0906). [`Version`] is a version of the store, named by its number
//! or by a date (MG-REQ-0552).
//!
//! [`store_catalog`] gives the store of a project (MG-REQ-0532) as the one catalog that every
//! connection attaches as [`STORE`]. A table of it is named with its schema, `raw.<table>`,
//! `gold.<table>`.

#![forbid(unsafe_code)]

mod adapter;
mod error;
mod files;
mod held;
mod intermediate;
mod opening;
mod read;
mod session;
mod snapshots;
mod sql;
mod sql_catalog;
mod store;
mod stream;
mod versions;
mod views;

pub use adapter::{Beside, DuckLakeAdapter, Left, Publication};
pub use error::DuckLakeError;
pub use files::file_bytes;
pub use intermediate::{IntermediateTables, StoredRow};
pub use opening::{opening, opening_statements};
pub use session::{DuckLakeSession, signature};
pub use snapshots::latest_snapshot;
pub use sql::{in_utc, parts as schema_and_name, qualified as qualified_table, storage_type};
pub use sql_catalog::SqlCatalog;
pub use store::{STORE, manifest_location, store_catalog, store_code};
pub use versions::Version;
pub use views::reads_own;
