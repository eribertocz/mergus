//! `mergus audit verify [--env <name>]`: walks the hash chains of the audit log and of the
//! manifests of an environment and reports every break (MG-REQ-1054.3 to MG-REQ-1054.5). It
//! changes nothing and writes no journal.

use mergus_ops::OpsSettings;
use mergus_project::read_configuration;

use crate::commands::diagnostic::Diagnostic;
use crate::commands::error::CliError;
use crate::commands::outcome::Outcome;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::validate::collect;
use crate::upkeep::{audit_chain, environment_chain};

/// Runs `audit verify` and returns its findings. With none, it gives the length of each
/// chain (MG-REQ-1054.5).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the audit log or the manifests cannot be read.
pub fn audit_verify(
    ports: &Ports<'_>,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let environment = ports.env;
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(diagnostics);
    };
    let settings = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let (entries, broken) = audit_chain(ports.files, &root, &settings.audit())?;
    diagnostics.extend(broken.into_iter().map(Diagnostic::of_finding));
    // An undeclared environment stopped the command before it ran (MG-REQ-1206.3).
    let Ok(seen) = configuration.for_environment(environment) else {
        return Ok(diagnostics);
    };
    let (length, broken) = environment_chain(ports.files, &root, &seen, environment)?;
    diagnostics.extend(broken.into_iter().map(Diagnostic::of_finding));
    if diagnostics.is_empty() {
        output.outcome(Outcome::ChainsWhole {
            entries,
            environment: environment.to_owned(),
            manifests: length,
        })?;
    }
    Ok(diagnostics)
}
