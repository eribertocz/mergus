//! `mergus diff <from> <to> [--json]`: how the current manifests of two environments differ,
//! in six sections (MG-REQ-1221). It changes nothing and exits 0 whatever the differences.

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::ValidDocument;
use mergus_cycle::{DiffError, DiffPorts, DiffProject, diff};
use mergus_ops::OpsSettings;
use mergus_project::{read_configuration, read_layout};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{FROM_ENV, TO_ENV};
use crate::commands::validate::collect;
use mergus_contracts::Diagnostic;

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// The code of an environment that never published (MG-REQ-1229).
const NEVER_PUBLISHED: &str = "MG-1206";

/// The `mergus_diff` document of the environments `from` and `to` (MG-REQ-1221.8), or the
/// diagnostics that stop the command: the project's configuration, `MG-1201` for an
/// environment the project does not declare (MG-REQ-1206.3), and `MG-1206` for one that
/// never published (MG-REQ-1229).
///
/// # Errors
///
/// Fails with [`CommandError::Unreadable`] when the project, a manifest, a pinned table or the
/// ops tables cannot be read, and with [`CommandError::Internal`] without a database.
pub(crate) fn document(
    ports: &Ports<'_>,
    from: &str,
    to: &str,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(Err(diagnostics));
    };
    let undeclared: Vec<Diagnostic> = [from, to]
        .into_iter()
        .filter_map(|environment| configuration.for_environment(environment).err())
        .map(|error| Diagnostic::of_code(UNDECLARED, error.to_string()))
        .collect();
    if !undeclared.is_empty() {
        return Ok(Err(undeclared));
    }
    let models = published_models(ports, &root);
    let missing = |what: &str| CommandError::Internal(format!("no database {what}"));
    let ops_database = ports
        .ops_waiting()
        .ok_or_else(|| missing("opens `ops.duckdb`"))?;
    let diff_ports = DiffPorts {
        files: ports.files,
        database: ports.database.ok_or_else(|| missing("attaches the gold"))?,
        ops_database: &ops_database,
    };
    let ops = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let project = DiffProject {
        root: &root,
        configuration: &configuration,
        ops: &ops,
        models: &models,
    };
    match diff(&diff_ports, &project, from, to) {
        Ok(document) => Ok(Ok(document)),
        Err(error @ DiffError::NeverPublished { .. }) => Ok(Err(vec![Diagnostic::of_code(
            NEVER_PUBLISHED,
            error.to_string(),
        )])),
        Err(error @ DiffError::Unreadable { .. }) => {
            Err(CommandError::Unreadable(error.to_string()))
        }
    }
}

/// The model of each published table of the project at `root`; a layout that cannot be read
/// names none, and each table is then its own model.
pub(crate) fn published_models(ports: &Ports<'_>, root: &Path) -> BTreeMap<String, String> {
    read_layout(ports.files, root)
        .map(|layout| {
            layout
                .models
                .iter()
                .filter_map(|model| Some((model.published_name()?, model.name.clone())))
                .collect()
        })
        .unwrap_or_default()
}

/// Runs `diff` on the environments of `invocation` and gives its document; returns the
/// diagnostics that stop it.
///
/// # Errors
///
/// Fails as [`document`] does, and when the output cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let from = invocation.value(FROM_ENV).unwrap_or_default();
    let to = invocation.value(TO_ENV).unwrap_or_default();
    match document(ports, from, to)? {
        Ok(document) => output
            .outcome(Outcome::Document(document))
            .map(|()| Vec::new()),
        Err(diagnostics) => Ok(diagnostics),
    }
}
