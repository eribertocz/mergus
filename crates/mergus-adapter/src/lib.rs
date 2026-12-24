//! Storage adapter contract (public API for third parties).
//!
//! An adapter connects Mergus to one storage format through the [`StorageAdapter`] trait and
//! its six operations (MG-REQ-0285): [`capabilities`](StorageAdapter::capabilities),
//! [`write`](StorageAdapter::write), [`commit`](StorageAdapter::commit),
//! [`pin_recipe`](StorageAdapter::pin_recipe), [`read_at`](StorageAdapter::read_at) and
//! [`expire`](StorageAdapter::expire). Data crosses the contract as Arrow record batches.
//!
//! [`read_rows_at`](StorageAdapter::read_rows_at) and
//! [`write_rows`](StorageAdapter::write_rows) are `read_at` and `write` on some rows, not more
//! operations (MG-REQ-0285.2): each has a default body over the six, so an adapter need not
//! implement it.
//!
//! [`check_capabilities`] compares what a run needs with what the adapter declares and refuses
//! any undeclared write mode or feature before data is read (MG-REQ-0287).
//!
//! [`FileSizes`], beside the contract, measures the files of a table at a version from the
//! storage's metadata, for the run limit on bytes scanned (MG-REQ-0718.2).
//!
//! [`Deferred`] and [`HeldRows`], beside the contract too, make one commit of many small appends
//! and one read of many small questions, for the registries of a run (MG-REQ-1355.2).

#![forbid(unsafe_code)]

mod adapter;
mod capabilities;
mod check;
mod deferred;
mod error;
mod files;
mod held;
mod rows;
mod version;

pub use adapter::{BatchStream, StorageAdapter};
pub use capabilities::{Capabilities, Versioning, WriteMode};
pub use check::{Requirement, check_capabilities};
pub use deferred::Deferred;
pub use error::{AdapterError, CapabilityError};
pub use files::FileSizes;
pub use held::HeldRows;
pub use rows::RowFilter;
pub use version::{PinRecipe, Retention, VersionRef};
