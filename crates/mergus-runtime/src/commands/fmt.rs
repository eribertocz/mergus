//! `mergus fmt [--check] [--dry-run] [--json]`: writes every `.sql` model of the project in the
//! one form of MG-REQ-0677, and touches nothing else (MG-REQ-0699).

use std::path::Path;

use crate::model_code;
use mergus_ports::PortError;
use mergus_project::{
    Layout, LayoutError, ModelLanguage, canonical_sql, check_sql_models, read_configuration,
    read_layout, read_model_options, read_sql_steps,
};
use serde_json::json;

use crate::commands::args::Invocation;
use crate::commands::diagnostic::Diagnostic;
use crate::commands::error::CliError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{CHECK, DRY_RUN};
use crate::commands::validate::{collect, known_names, source_line};

/// The exit code of `--check` when a file is not in its form (MG-REQ-0699.3).
const WOULD_CHANGE: u8 = 1;

/// Runs `fmt` for `invocation` and returns its exit code and diagnostics.
///
/// # Errors
///
/// Fails when `--check` and `--dry-run` come together, the project cannot be found, a file
/// cannot be read or written, or a new text does not read back as the same model
/// (MG-REQ-0677.7).
pub fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    let (check, dry_run) = (invocation.flag(CHECK), invocation.flag(DRY_RUN));
    if check && dry_run {
        return Err(CliError::ConflictingOptions {
            first: CHECK,
            second: DRY_RUN,
        });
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
            written.map_err(|error| CliError::Unwritable {
                path: file.display().to_string(),
                message: error.to_string(),
            })?;
        }
    }
    let paths: Vec<&str> = changed.iter().map(|(path, _)| path.as_str()).collect();
    if output.json() {
        output.object(&json!({ "changed": paths }))?;
    } else {
        let lines: String = paths.iter().map(|path| format!("{path}\n")).collect();
        output.report(&lines)?;
    }
    let fails = check && !paths.is_empty();
    let code = if fails { WOULD_CHANGE } else { exit::SUCCESS };
    Ok((code, Vec::new()))
}

/// The layout of the project at `root` when its `.sql` models have no error, otherwise every
/// error `validate` reports for them (MG-REQ-0699.1). The layout and the configuration give the
/// names a model may read, so their errors come first.
fn valid(ports: &Ports<'_>, root: &Path) -> Result<Result<Layout, Vec<Diagnostic>>, CliError> {
    let mut found = Vec::new();
    let layout = collect(read_layout(ports.files, root), &mut found)?;
    let configuration = collect(read_configuration(ports.files, root), &mut found)?;
    if let (Some(layout), Some(configuration)) = (layout, configuration) {
        let options = collect(
            read_model_options(ports.files, root, &layout),
            &mut Vec::new(),
        )?;
        let project = (&layout, &configuration, options.as_deref());
        let (known, _) = known_names(ports, root, project, &mut found)?;
        let checked = check_sql_models(ports.files, root, &layout, &known, ports.sql_parser);
        collect(checked, &mut found)?;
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
/// MG-REQ-0677, sorted by path.
fn changed(
    ports: &Ports<'_>,
    root: &Path,
    layout: &Layout,
) -> Result<Vec<(String, String)>, CliError> {
    let mut changed = Vec::new();
    for model in &layout.models {
        if model.language != ModelLanguage::Sql {
            continue;
        }
        let read = ports.files.read(&root.join(&model.path));
        let bytes = read.map_err(|error| CliError::Unreadable(error.to_string()))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let steps = read_sql_steps(&model.path, &text).map_err(internal)?;
        let written = canonical_sql(&model.path, &steps).map_err(internal)?;
        if written == text {
            continue;
        }
        let code = |text: &str| -> Result<String, CliError> {
            model_code(ports.sql_parser, &model.path, text)
                .map_err(|error: PortError| CliError::Unreadable(error.to_string()))
        };
        if code(&text)? != code(&written)? {
            return Err(CliError::Internal(format!(
                "the canonical form of `{}` is not the same model; nothing was written",
                model.path
            )));
        }
        changed.push((model.path.clone(), written));
    }
    changed.sort();
    Ok(changed)
}

/// The internal error of a checked model whose steps cannot be read or do not read back.
fn internal(error: LayoutError) -> CliError {
    CliError::Internal(error.to_string())
}
