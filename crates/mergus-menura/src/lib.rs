//! Bridge to Menura contracts.
//!
//! Mergus is pinned to one Menura release, [`MENURA_VERSION`] (MG-REQ-0299). It never links
//! Menura code: it runs the program `menura` found on `PATH` through the `Process` port
//! (MG-REQ-0230) and reads the documents it prints. Every document is checked against the
//! schema of the pinned release, vendored under `vendor/menura/<version>/`, and must carry the
//! contract its command prints ([`read_output`], MG-REQ-0299.5).
//!
//! [`Menura::probe_version`] reads the program's version from the migration report of
//! `menura migrate` and accepts only the pin's major version, not older than the pin
//! (MG-REQ-0299.4).
//!
//! [`MENURA_VERSION`]: mergus_contracts::names::MENURA_VERSION

#![forbid(unsafe_code)]

mod command;
mod document;
mod error;
mod version;

use std::path::Path;

use mergus_ports::{Environment, Process};

pub use command::install_command;
pub use document::{Document, read_output};
pub use error::MenuraError;

/// The Menura program, reached through the ports given by the caller.
pub struct Menura<'a> {
    process: &'a dyn Process,
    environment: &'a dyn Environment,
}

impl<'a> Menura<'a> {
    /// Returns the bridge that runs Menura through `process`, finding it on the `PATH` read
    /// through `environment`.
    #[must_use]
    pub fn new(process: &'a dyn Process, environment: &'a dyn Environment) -> Self {
        Self {
            process,
            environment,
        }
    }

    /// Runs `menura migrate --model <model>` and returns the program's version, the
    /// `producer.compiler_version` of the migration report it prints (MG-REQ-0299.4). The rest
    /// of the report is ignored.
    ///
    /// # Errors
    ///
    /// Fails with [`MenuraError::Missing`] when the program is not on `PATH`, with
    /// [`MenuraError::Version`] when its version has another major version than the pin or
    /// is older than the pin, and with [`MenuraError::Command`] when `migrate` prints no valid
    /// migration report (MG-REQ-0299.5).
    pub fn probe_version(&self, model: &Path) -> Result<String, MenuraError> {
        let report = command::run(
            self.process,
            self.environment,
            command::Command::Migrate { model },
        )?;
        let found = report
            .pointer("/producer/compiler_version")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if version::accepted(&found) {
            Ok(found)
        } else {
            Err(MenuraError::Version { found })
        }
    }
}
