//! Bridge to Menura contracts.
//!
//! Mergus is pinned to one Menura release, [`MENURA_VERSION`] (MG-REQ-0299). It never links
//! Menura code: it runs the program `menura` through the `Process` port (MG-REQ-0230), with no
//! secret in its environment (MG-REQ-1067), and reads the documents it prints. [`Finder`] finds
//! that program, or downloads it verified (MG-REQ-0221). Every document is checked against the
//! schema of the pinned release, vendored under `vendor/menura/<version>/`, and must carry the
//! contract its command prints ([`read_output`], MG-REQ-0299.5).
//!
//! [`Menura::probe_version`] reads the program's version from the migration report of
//! `menura migrate` and accepts only the pin's major version, not older than the pin
//! (MG-REQ-0299.4, MG-REQ-0221.4).
//!
//! [`Menura::validate`] runs `menura validate` with the model and a candidate `catalog_schema`;
//! [`ValidationReport::blocking`] gives what blocks the schema gate: every error and every new
//! `W0*` warning (MG-REQ-0232). [`Menura::integrity_checks`] runs `menura integrity-checks`
//! unless the given document was generated for the same `model_hash` and `schema_document_id`
//! (MG-REQ-0236). [`IntegrityChecks::checks`] reads its checks, and [`bind`] binds their
//! parameters by position: a `value` unchanged and `time_zone` to `UTC` (MG-REQ-0234.1).
//! [`Check::summary`] reads the summary a check of kind `summary` declares, [`summary_range`]
//! gives the range it is built over, and [`bind_summary`] binds its periods (MG-REQ-0237).
//!
//! [`MENURA_VERSION`]: mergus_contracts::names::MENURA_VERSION

#![forbid(unsafe_code)]

mod check;
mod check_error;
mod command;
mod document;
mod error;
mod find;
mod integrity;
mod period;
mod report;
mod version;

use std::path::Path;

use mergus_contracts::names::MENURA_PROGRAM;
use mergus_ports::{Environment, Process};

pub use check::{
    Argument, BOUND_TIME_ZONE, Binding, Build, Check, CheckKind, Parameter, Summary, bind,
    bind_summary,
};
pub use check_error::{BindError, MissingMember};
pub use document::{Document, read_output};
pub use error::MenuraError;
pub use find::{Archive, Finder, Found, Origin};
pub use integrity::{IntegrityChecks, IntegrityInputs};
pub use period::{Grain, RangeError, SummaryRange, summary_range};
pub use report::{Finding, ValidationReport};

/// The Menura program, reached through the ports given by the caller.
pub struct Menura<'a> {
    process: &'a dyn Process,
    environment: &'a dyn Environment,
    program: String,
}

impl<'a> Menura<'a> {
    /// Returns the bridge that runs Menura through `process`, finding it on the `PATH` read
    /// through `environment`.
    #[must_use]
    pub fn new(process: &'a dyn Process, environment: &'a dyn Environment) -> Self {
        Self::at(process, environment, MENURA_PROGRAM)
    }

    /// Returns the bridge that runs the Menura of the file `program`, which [`Finder::find`]
    /// found.
    #[must_use]
    pub fn at(process: &'a dyn Process, environment: &'a dyn Environment, program: &str) -> Self {
        Self {
            process,
            environment,
            program: program.to_owned(),
        }
    }

    /// Runs `command` and reads the document it prints.
    fn run(&self, command: command::Command<'_>) -> Result<serde_json::Value, MenuraError> {
        command::run(self.process, (self.environment, &self.program), command)
    }

    /// Runs `menura migrate --model <model>` and returns the program's version, the
    /// `producer.compiler_version` of the migration report it prints (MG-REQ-0299.4). The rest
    /// of the report is ignored.
    ///
    /// # Errors
    ///
    /// Fails with [`MenuraError::Missing`] when the program is not there, with
    /// [`MenuraError::Version`] when its version has another major version than the pin or
    /// is older than the pin, and with [`MenuraError::Command`] when `migrate` prints no valid
    /// migration report (MG-REQ-0299.5).
    pub fn probe_version(&self, model: &Path) -> Result<String, MenuraError> {
        let report = self.run(command::Command::Migrate { model })?;
        let found = report
            .pointer("/producer/compiler_version")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if version::accepted(&found) {
            Ok(found)
        } else {
            Err(MenuraError::Version {
                program: self.program.clone(),
                found,
            })
        }
    }

    /// Runs `menura validate --model <model> --catalog-schema <catalog_schema>` and returns
    /// its report. A report with errors is a result, not a failure (MG-REQ-0299.6).
    ///
    /// # Errors
    ///
    /// Fails with [`MenuraError::Missing`] when the program is not there, and with
    /// [`MenuraError::Command`] when `validate` prints no valid validation report
    /// (MG-REQ-0299.5).
    pub fn validate(
        &self,
        model: &Path,
        catalog_schema: &Path,
    ) -> Result<ValidationReport, MenuraError> {
        let report = self.run(command::Command::Validate {
            model,
            catalog_schema,
        })?;
        Ok(ValidationReport::read(&report))
    }

    /// Returns `cached` when it was generated for the `model_hash` and the
    /// `schema_document_id` of `inputs`; otherwise runs
    /// `menura integrity-checks --model <model> --catalog-schema <schema> --dialect duckdb`
    /// and returns its document for them (MG-REQ-0236).
    ///
    /// # Errors
    ///
    /// Fails with [`MenuraError::Missing`] when the program is not there, and with
    /// [`MenuraError::Command`] when the command prints no valid `integrity_checks`
    /// (MG-REQ-0299.5).
    pub fn integrity_checks(
        &self,
        cached: Option<IntegrityChecks>,
        inputs: &IntegrityInputs<'_>,
    ) -> Result<IntegrityChecks, MenuraError> {
        if let Some(cached) = cached.filter(|cached| cached.is_current(inputs)) {
            return Ok(cached);
        }
        let document = self.run(command::Command::IntegrityChecks {
            model: inputs.model,
            catalog_schema: inputs.catalog_schema,
        })?;
        Ok(IntegrityChecks {
            model_hash: inputs.model_hash.to_owned(),
            schema_document_id: inputs.schema_document_id.to_owned(),
            document,
        })
    }
}
