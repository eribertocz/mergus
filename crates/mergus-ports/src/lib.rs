//! I/O traits and their real implementations.
//!
//! Everything that touches the outside world goes through one of these traits
//! (MG-REQ-0130). Ports are passed explicitly, as constructor or context arguments; this crate
//! has no global or thread-local instance (MG-REQ-0132). The real implementations compile only
//! with the feature `real` (MG-REQ-0133); `mergus-sim` holds the simulated ones (MG-REQ-0131).

#![forbid(unsafe_code)]

// The unit tests and the integration tests share `tests/scratch`, which names this crate.
#[cfg(all(test, feature = "real"))]
extern crate self as mergus_ports;

mod archive;
mod clock;
mod column;
mod database;
mod disk;
mod download;
mod ducklake;
mod environment;
mod error;
mod extension;
mod file_system;
mod keychain;
mod lock;
mod macros;
mod message;
mod moved;
mod network;
mod object_store;
mod once;
mod place;
mod process;
mod python;
mod python_installer;
mod quote;
mod random;
mod resources;
mod session;
mod source;
mod spawn;
mod sql_parser;
mod sql_text;
mod tls;
pub mod types;

#[cfg(feature = "real")]
#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "MG-REQ-0130: the real implementations are the only code allowed to touch the world"
)]
pub mod real;

pub use archive::program_in;
pub use clock::{Clock, MonotonicTime, Timestamp};
pub use column::{ResultColumn, is_column_type};
pub use database::{Database, DatabaseConnection, DatabaseLocation, SqlValue};
pub use disk::Disk;
pub use download::{Undownloaded, download, host_of};
pub use ducklake::{DuckLakeAccess, DuckLakeCatalog, catalog_tables};
pub use environment::Environment;
pub use error::PortError;
pub use extension::{Extension, LoadedExtension};
pub use file_system::{Entry, EntryKind, FileLock, FileSystem, SeekRead};
pub use keychain::Keychain;
pub use lock::{RefusedAccess, SessionLock};
pub use macros::{CatalogMacro, MacroRun};
pub use message::{Message, Said};
pub use moved::{check_place, name_new_place, placed_elsewhere};
pub use network::{Connection, HttpRequest, HttpResponse, Network};
pub use object_store::ObjectStore;
pub use once::{ParseOnce, ReadOnce};
pub use place::{Cause, Operation, Place, PortName};
pub use process::{Process, ProcessCommand, ProcessOutput, passed_variables};
pub use python::{
    Conversation, PYTHON_TREE_VERSION, Python, PythonCall, PythonFunction, PythonImport,
    PythonParameter, PythonParameterKind, PythonReturn, PythonReturned, PythonSegment, PythonTree,
    Talk,
};
pub use python_installer::{PythonInstallError, PythonInstaller, PythonVersions};
pub use quote::{
    quote_identifier, quote_integer, quote_literal, quote_postgres_identifier, quote_qualified,
};
pub use random::Random;
pub use resources::{Resources, SessionLimit};
pub use session::PostgresSource;
pub use source::{SourceConnector, SourceReader};
pub use spawn::{Child, Spawner};
pub use sql_parser::SqlParser;
pub use sql_text::SqlText;
#[doc(hidden)]
pub use sql_text::check_placeholders;
pub use tls::{
    is_local, verified_catalog, verified_connection, verified_secret, without_credentials,
};

/// Whether a run is cancelled (MG-REQ-0708.1). Every clone shares one flag: it is set once,
/// by the CLI on Ctrl-C, and read anywhere, so the run cycle and the engines it calls see the
/// same token. [`Python::run`] polls it while its child runs.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl CancelToken {
    /// Returns a token that is not cancelled.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancels the run. Cancelling twice changes nothing.
    pub fn cancel(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Returns the flag of the token, which a signal handler sets.
    #[cfg(all(feature = "real", unix))]
    pub(crate) fn flag(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        std::sync::Arc::clone(&self.cancelled)
    }

    /// Returns whether the run is cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What a person reads of `error`, whose text the message files of a higher layer hold.
#[cfg(all(test, feature = "real"))]
fn said(error: &PortError) -> String {
    error
        .text::<mergus_contracts::Text, mergus_contracts::Value>()
        .to_string()
}
