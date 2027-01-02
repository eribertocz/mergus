//! `mergus fmt [--check] [--dry-run] [--json]`: writes every `.sql` model of the project in the
//! one form of MG-REQ-0677, and touches nothing else (MG-REQ-0699).

use std::path::Path;

use mergus_cycle::project_diagnostic;
use mergus_plan::{Form, form_of};
use mergus_project::{DUCKDB, Layout, ProjectError, read_layout, read_query};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{CHECK, DRY_RUN};
use crate::commands::validate::{collect, source_line};
use mergus_command::UsageError;
use mergus_contracts::{Diagnostic, Told, text};

/// The exit code of `--check` when a file is not in its form (MG-REQ-0699.3).
const WOULD_CHANGE: u8 = 1;

/// Runs `fmt` for `invocation` and returns its exit code and diagnostics.
///
/// # Errors
///
/// Fails when `--check` and `--dry-run` come together, the project cannot be found, a file
/// cannot be read or written, or a new text does not read back as the same model
/// (MG-REQ-0677.7).
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CommandError> {
    let (check, dry_run) = (invocation.flag(CHECK), invocation.flag(DRY_RUN));
    if check && dry_run {
        return Err(UsageError::ConflictingOptions {
            first: CHECK,
            second: DRY_RUN,
        }
        .into());
    }
    let root = project::find(ports.environment, ports.files)?;
    let layout = match valid(ports, &root)? {
        Ok(layout) => layout,
        Err(diagnostics) => return Ok((exit::SUCCESS, diagnostics)),
    };
    // Every text is read back before the first file is written.
    let changed = changed(ports, &root, &layout)?;
    if !check && !dry_run {
        for (path, text) in &changed {
            let file = root.join(path);
            let written = ports.files.write(&file, text.as_bytes());
            written.map_err(|error| CommandError::Unwritable {
                path: file.display().to_string(),
                message: error.text(),
            })?;
        }
    }
    let fails = check && !changed.is_empty();
    let changed = changed.into_iter().map(|(path, _)| path).collect();
    output.outcome(Outcome::Formatted { changed })?;
    let code = if fails { WOULD_CHANGE } else { exit::SUCCESS };
    Ok((code, Vec::new()))
}

/// The layout of the project at `root` when its `.sql` models have no error, otherwise every
/// error `validate` reports for them (MG-REQ-0699.1). Those of the declarations come first.
fn valid(ports: &Ports<'_>, root: &Path) -> Result<Result<Layout, Vec<Diagnostic>>, CommandError> {
    let mut found = Vec::new();
    let layout = collect(read_layout(ports.files, root), &mut found)?;
    if let Some(layout) = layout {
        for model in &layout.models {
            let read = read_query(&model.declaration, &layout.declarations, ports.sql_parser);
            let read = read.map_err(|error| CommandError::Unreadable(error.text()))?;
            if let Some(Err(faults)) = read {
                let refused = faults.into_iter().map(ProjectError::Pauta);
                found.extend(refused.map(|error| project_diagnostic(&error)));
            }
        }
        if found.is_empty() {
            return Ok(Ok(layout));
        }
    }
    for diagnostic in &mut found {
        diagnostic.source = source_line(ports.files, root, diagnostic);
    }
    Ok(Err(found))
}

/// The path and the new text of each `.sql` model of `layout` that is not in the form of
/// MG-REQ-0677, sorted by path. A text whose steps cannot be told apart stays as it is.
fn changed(
    ports: &Ports<'_>,
    root: &Path,
    layout: &Layout,
) -> Result<Vec<(String, String)>, CommandError> {
    let mut changed = Vec::new();
    for model in &layout.models {
        if model.declaration.code_of(DUCKDB).is_none() {
            continue;
        }
        let read = ports.files.read(&root.join(&model.path));
        let bytes = read.map_err(|error| CommandError::Unreadable(error.text()))?;
        let text = String::from_utf8_lossy(&bytes);
        let formed = form_of(model, layout, &text, ports.sql_parser);
        match formed.map_err(|error| CommandError::Unreadable(error.text()))? {
            Form::Same => {}
            Form::Written(written) => changed.push((model.path.clone(), written)),
            Form::Different => {
                let path = &model.path;
                return Err(CommandError::Internal(text!(
                    "runtime-not-the-same-model",
                    path
                )));
            }
        }
    }
    changed.sort();
    Ok(changed)
}
