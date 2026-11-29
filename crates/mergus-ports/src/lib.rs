//! I/O traits and their real implementations.
//!
//! Everything that touches the outside world goes through one of these traits
//! (MG-REQ-0130). Ports are passed explicitly, as constructor or context arguments; this crate
//! has no global or thread-local instance (MG-REQ-0132). The real implementations compile only
//! with the feature `real` (MG-REQ-0133); `mergus-sim` holds the simulated ones (MG-REQ-0131).

#![forbid(unsafe_code)]

mod clock;
mod column;
mod database;
mod ducklake;
mod environment;
mod error;
mod file_system;
mod keychain;
mod macros;
mod network;
mod object_store;
mod process;
mod python;
mod random;
mod session;
mod source;
mod sql_parser;

#[cfg(feature = "real")]
#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "MG-REQ-0130: the real implementations are the only code allowed to touch the world"
)]
pub mod real;

pub use clock::{Clock, MonotonicTime, Timestamp};
pub use column::{ResultColumn, is_column_type};
pub use database::{
    Database, DatabaseConnection, DatabaseLocation, Extension, LoadedExtension, PostgresSource,
    SqlValue,
};
pub use ducklake::{DuckLakeAccess, DuckLakeCatalog};
pub use environment::Environment;
pub use error::PortError;
pub use file_system::{FileLock, FileSystem, SeekRead};
pub use keychain::Keychain;
pub use macros::{CatalogMacro, MacroRun};
pub use network::{Connection, HttpRequest, HttpResponse, Network};
pub use object_store::ObjectStore;
pub use process::{Process, ProcessCommand, ProcessOutput};
pub use python::{
    PYTHON_TREE_VERSION, Python, PythonCall, PythonFunction, PythonImport, PythonParameter,
    PythonParameterKind, PythonReturn, PythonReturned, PythonSegment, PythonTree,
};
pub use random::Random;
pub use source::{SourceConnector, SourceReader};
pub use sql_parser::SqlParser;
