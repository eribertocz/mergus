//! `mergus status [--env <name>] [--json]`: each table of the current manifest of an
//! environment as healthy, warning or failing, with why (MG-REQ-1121). It changes nothing.
//! The reports of `status`, `lineage` and `audit --at`, which each print one document alone
//! with `--json`, are dispatched here ([`report`], [`alone`]).

use std::collections::BTreeMap;

use crate::{ReadPorts, current_manifest, read_project};
use mergus_contracts::ValidDocument;
use mergus_ops::{Checked, OpsSettings};
use mergus_project::{Configuration, read_configuration, read_layout};

use crate::commands::args::{self, Invocation};
use crate::commands::diagnostic::Diagnostic;
use crate::commands::environment::undeclared;
use crate::commands::error::CliError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{Command, ENV};
use crate::commands::validate::collect;

/// The code of an environment that never published (MG-REQ-1229).
const NEVER_PUBLISHED: &str = "MG-1206";

/// What separates the columns of a line of the human output.
const GAP: &str = "  ";

/// The `mergus_status` document of the environment `ports.env` (MG-REQ-1121.4), or the
/// diagnostics that stop the command: the project's configuration, an undeclared
/// environment, which the caller reports (MG-REQ-1206.3), and `MG-1206` when the environment
/// never published (MG-REQ-1229).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the project, the manifest or the ops tables cannot
/// be read, and with [`CliError::Internal`] without an ops database.
pub fn document(
    ports: &Ports<'_>,
    run_id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CliError> {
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
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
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
        .ops_database
        .ok_or_else(|| CliError::Internal("no database opens `ops.duckdb`".to_owned()))?;
    let now = ports.clock.now();
    let breaches = breaches(ports, (&root, run_id), (&seen, &configuration), warnings);
    let checked = Checked {
        manifest: &manifest,
        models: &models,
        breaches: &breaches,
        now,
    };
    mergus_ops::status(database, ports.files, &settings, &checked)
        .map(Ok)
        .map_err(|error| CliError::Unreadable(error.to_string()))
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

/// The human output of `document`: one line per table, its name padded to the longest,
/// its state and, when it has any, its reasons joined by `; ` (MG-REQ-1121.5).
pub fn lines(document: &ValidDocument) -> String {
    let tables = document.value()["tables"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    let width = tables
        .iter()
        .map(|table| text(&table["name"]).chars().count())
        .max()
        .unwrap_or_default();
    let mut lines = String::new();
    for table in &tables {
        let name = text(&table["name"]);
        let reasons: Vec<String> = table["reasons"]
            .as_array()
            .map(|reasons| reasons.iter().map(text).collect())
            .unwrap_or_default();
        let mut line = format!("{name:<width$}{GAP}{}", text(&table["state"]));
        if !reasons.is_empty() {
            line.push_str(GAP);
            line.push_str(&reasons.join("; "));
        }
        lines.push_str(&line);
        lines.push('\n');
    }
    lines
}

/// The human output of `status`, `lineage` or `audit --at`, or the diagnostics that stop it.
///
/// # Errors
///
/// Fails as [`document`], [`crate::commands::lineage::document`] and [`crate::commands::audit_at::document`] do,
/// and when the output cannot be written.
pub fn report(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let run_id = output.run_id().to_owned();
    let mut warnings = Vec::new();
    let (document, text): (_, fn(&ValidDocument) -> String) = match invocation.command {
        Command::Lineage => (
            crate::commands::lineage::document(ports, invocation)?,
            crate::commands::lineage::tree,
        ),
        Command::Audit => (
            crate::commands::audit_at::document(ports, invocation)?,
            crate::commands::audit_at::lines,
        ),
        _ => (document(ports, &run_id, &mut warnings)?, lines),
    };
    // MG-REQ-0731.5: beside the document, the warning is printed for a person.
    for warning in &warnings {
        output.aside(warning)?;
    }
    match document {
        Ok(document) => output.report(&text(&document)).map(|()| Vec::new()),
        Err(diagnostics) => Ok(diagnostics),
    }
}

/// With `--json`, prints the `mergus_status`, `mergus_lineage` or `mergus_audit_at` document
/// alone when the command does not stop and returns its exit code (MG-REQ-0261.1,
/// MG-REQ-1121.4, MG-REQ-1122.5, MG-REQ-1123.5); `None` otherwise, and the command then runs and reports as any other.
pub fn alone(
    ports: &Ports<'_>,
    arguments: &[String],
    failed: bool,
    output: &mut Output<'_>,
) -> Result<Option<u8>, CliError> {
    let Ok(invocation) = args::parse(arguments) else {
        return Ok(None);
    };
    let documented = matches!(
        invocation.command,
        Command::Status | Command::Lineage | Command::Audit
    );
    if failed || !documented || !output.json() {
        return Ok(None);
    }
    let env = invocation.value(ENV).unwrap_or(mergus_project::PROD);
    let ports = &ports.on_environment(env);
    if undeclared(ports)?.is_some() {
        return Ok(None);
    }
    let run_id = output.run_id().to_owned();
    let mut warnings = Vec::new();
    let document = match invocation.command {
        Command::Lineage => crate::commands::lineage::document(ports, &invocation),
        Command::Audit => crate::commands::audit_at::document(ports, &invocation),
        _ => document(ports, &run_id, &mut warnings),
    };
    match document {
        Ok(Ok(document)) => {
            output.document(&document)?;
            // Standard output holds the document alone: the warning goes to standard error.
            for warning in &warnings {
                output.aside(warning)?;
            }
            Ok(Some(exit::SUCCESS))
        }
        Ok(Err(_)) | Err(_) => Ok(None),
    }
}
