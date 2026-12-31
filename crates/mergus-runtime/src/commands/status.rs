//! `mergus status [--env <name>] [--json]`: each table of the current manifest of an
//! environment as healthy, warning or failing, with why (MG-REQ-1121). It changes nothing.
//! The documents of `status`, `lineage` and `audit --at` are given here ([`report`]).

use mergus_cycle::{RawNow, ReadPorts, raw_now, read_project};
use mergus_ops::Checked;
use mergus_project::{Configuration, ReadProject, read_configuration};
use mergus_publish::current_manifest;

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::freshness;
use crate::commands::halt::Halt;
use crate::commands::metrics;
use crate::commands::ops::settings;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::Command;
use crate::commands::validate::collect;
use mergus_contracts::{Diagnostic, Told, ValidDocument, text};

/// The code of an environment that never published (MG-REQ-1229).
const NEVER_PUBLISHED: &str = "MG-1206";

/// The `mergus_status` document of the environment `ports.env` (MG-REQ-1121.4), or the
/// diagnostics that stop the command: the project's configuration, an undeclared
/// environment, which the caller reports (MG-REQ-1206.3), and `MG-1206` when the environment
/// never published (MG-REQ-1229).
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the project, the manifest or the ops tables cannot
/// be read, and with [`CommandError::Internal`] without operations.
pub(crate) fn document(
    ports: &Ports<'_>,
    run_id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CommandError> {
    let environment = ports.env;
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(Err(diagnostics));
    };
    let Ok(seen) = configuration.for_environment(environment) else {
        return Ok(Err(diagnostics));
    };
    let manifest = current_manifest(ports.files, &root, &seen, environment)
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    let Some(manifest) = manifest else {
        return Ok(Err(vec![Diagnostic::of_code(
            NEVER_PUBLISHED,
            text!("runtime-never-published", environment),
        )]));
    };
    let settings = settings(ports, &root)?;
    let database = ports.operations()?;
    let now = ports.clock.now();
    let read = read(ports, (&root, run_id), &seen, warnings);
    let breaches = read.as_ref().map(|read| {
        let facts = freshness::facts(ports, &root, &[]);
        freshness::breaches(ports, read, &facts)
    });
    let raw = match read.as_ref().map(|read| raw_now(&ports.cycle(), read)) {
        Some(Ok(raw)) => raw,
        // A store that cannot be read is not one whose raw is complete.
        Some(Err(stop)) => return Halt::from(stop).ending().map(|(_, problems)| Err(problems)),
        None => RawNow::default(),
    };
    let checked = Checked {
        manifest: &manifest,
        breaches: &breaches.unwrap_or_default(),
        now,
        raw_completed_at: raw.completed_at,
        missing: &raw.missing,
    };
    mergus_ops::status(database, ports.files, &settings, &checked)
        .map(Ok)
        .map_err(|error| CommandError::Unreadable(error.text()))
}

/// The project as the environment sees it, for its tables in breach (MG-REQ-1121.2,
/// MG-REQ-0732.1) and what raw lacks (MG-REQ-0754.3); `None` when stage 1 cannot read it. The
/// project's Python reads its `.py` models; when it cannot be started, the warning `MG-0719` in
/// `warnings` says the tables whose lineage passes through one are not judged (MG-REQ-0731.5).
fn read(
    ports: &Ports<'_>,
    (root, run_id): (&std::path::Path, &str),
    seen: &Configuration,
    warnings: &mut Vec<Diagnostic>,
) -> Option<ReadProject> {
    let python = freshness::project_python(ports, root, run_id)
        .map_err(|warning| warnings.push(*warning))
        .ok()
        .flatten();
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: python.as_deref(),
        database: database_of(ports),
    };
    let mut read = read_project(&read_ports, root).ok()?;
    read.configuration = seen.clone();
    Some(read)
}

/// The DuckDB of `ports`.
fn database_of<'p>(ports: &'p Ports<'_>) -> Option<&'p dyn mergus_ports::Database> {
    ports.database
}

/// Gives the document of `status`, `lineage` or `audit --at`, or returns the diagnostics that
/// stop it.
///
/// # Errors
///
/// Fails as [`document`], [`super::lineage::document`] and [`super::audit_at::document`] do,
/// and when the output cannot be written.
pub(crate) fn report(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let run_id = output.run_id().to_owned();
    let mut warnings = Vec::new();
    let document = match invocation.command {
        Command::Lineage => super::lineage::document(ports, invocation)?,
        Command::Audit => super::audit_at::document(ports, invocation)?,
        _ => document(ports, &run_id, &mut warnings)?,
    };
    // MG-REQ-0731.5: beside the document, the warning is said for a person.
    for warning in &warnings {
        output.aside(warning)?;
    }
    if invocation.command == Command::Status && document.is_ok() {
        let root = project::find(ports.environment, ports.files)?;
        if metrics::none(ports.files, &root) {
            output.progress(&text!("runtime-no-metrics"))?;
        }
    }
    match document {
        Ok(document) => output
            .outcome(Outcome::Document(document))
            .map(|()| Vec::new()),
        Err(diagnostics) => Ok(diagnostics),
    }
}
