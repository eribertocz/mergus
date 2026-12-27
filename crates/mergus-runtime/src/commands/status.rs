//! `mergus status [--env <name>] [--json]`: each table of the current manifest of an
//! environment as healthy, warning or failing, with why (MG-REQ-1121). It changes nothing.
//! The documents of `status`, `lineage` and `audit --at` are given here ([`report`]).

use std::collections::BTreeMap;

use mergus_contracts::ValidDocument;
use mergus_cycle::{ReadPorts, read_project};
use mergus_ops::{Checked, OpsSettings};
use mergus_project::{Configuration, read_configuration, read_layout};
use mergus_publish::current_manifest;

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::metrics;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::Command;
use crate::commands::validate::collect;
use mergus_contracts::Diagnostic;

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
/// be read, and with [`CommandError::Internal`] without an ops database.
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
        .map_err(|error| CommandError::Unreadable(error.to_string()))?;
    let Some(manifest) = manifest else {
        return Ok(Err(vec![Diagnostic::of_code(
            NEVER_PUBLISHED,
            format!("the environment `{environment}` never published: it has no current manifest"),
        )]));
    };
    // The model of each published table; a layout that cannot be read names none, and each
    // table is then its own model.
    let models: BTreeMap<String, String> = read_layout(ports.files, &root)
        .map(|layout| {
            layout
                .models
                .iter()
                .filter_map(|model| Some((model.published_name()?, model.name.clone())))
                .collect()
        })
        .unwrap_or_default();
    let settings = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let database = ports
        .ops_waiting()
        .ok_or_else(|| CommandError::Internal("no database opens `ops.duckdb`".to_owned()))?;
    let now = ports.clock.now();
    let breaches = breaches(ports, (&root, run_id), (&seen, &configuration), warnings);
    let checked = Checked {
        manifest: &manifest,
        models: &models,
        breaches: &breaches,
        now,
    };
    mergus_ops::status(&database, ports.files, &settings, &checked)
        .map(Ok)
        .map_err(|error| CommandError::Unreadable(error.to_string()))
}

/// The reason of each table in breach now (MG-REQ-1121.2, MG-REQ-0732.1): a table is then
/// `warning`. A project stage 1 cannot read has none. The project's Python reads its `.py`
/// models; when it cannot be started, the warning `MG-0719` in `warnings` says the tables
/// whose lineage passes through one are not judged (MG-REQ-0731.5).
fn breaches(
    ports: &Ports<'_>,
    (root, run_id): (&std::path::Path, &str),
    (seen, every): (&Configuration, &Configuration),
    warnings: &mut Vec<Diagnostic>,
) -> BTreeMap<String, String> {
    let python = crate::commands::freshness::project_python(ports, root, run_id)
        .map_err(|warning| warnings.push(*warning))
        .ok()
        .flatten();
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: python.as_deref(),
        database: database_of(ports),
    };
    read_project(&read_ports, root)
        .map(|mut read| {
            read.configuration = seen.clone();
            let facts = crate::commands::freshness::facts(ports, (root, every), &[]);
            crate::commands::freshness::breaches(ports, &read, &facts)
        })
        .unwrap_or_default()
}

/// The DuckDB of `ports`, which reads `macros/`.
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
            output.progress(metrics::NONE)?;
        }
    }
    match document {
        Ok(document) => output
            .outcome(Outcome::Document(document))
            .map(|()| Vec::new()),
        Err(diagnostics) => Ok(diagnostics),
    }
}
