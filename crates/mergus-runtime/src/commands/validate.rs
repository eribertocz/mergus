//! `mergus validate`: every check of `mergus-project`, every problem in one pass, nothing
//! written (MG-REQ-1345).

use std::path::Path;

use crate::commands::diagnostic::{source_diagnostic, storage_diagnostic};
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_cycle::{
    ProjectView, ReadError, check_storage, project_diagnostic, secret_diagnostic,
    uncarried_columns, warning_diagnostic,
};
use mergus_ports::FileSystem;
use mergus_project::{
    Configuration, KnownTables, Layout, LayoutError, Macros, ModelOptions, ReadProject, SecretForm,
    check_sql_models, parameter_name_problems, read_configuration, read_layout, read_macros,
    read_model_options,
};
use mergus_publish::{Guarantee, TableMode, gold_capabilities, guarantee, table_level};
use mergus_quality::model_tests;
use mergus_security::Reference;
use mergus_source::check_sources;

use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use mergus_contracts::{Diagnostic, Location};

/// Runs stage 1 on the project found from the current directory and returns every
/// diagnostic: those of the layout, then of the configuration, then of the folder options
/// and of the tests of the models (MG-REQ-0806.7),
/// then of the storage of the zones by `mergus-cycle` (MG-REQ-0501), then of the sources by
/// `mergus-source` (MG-REQ-0409, MG-REQ-0414, MG-REQ-0416), then of the
/// `.sql` models, parsed by DuckDB through `ports.sql_parser` (MG-REQ-0193), then of the secret
/// files (MG-REQ-1354.3), then those of the project read as a run reads it, its `.py` models
/// included. The folder options
/// are checked only when the layout is valid, since they name its models; the storage and the
/// sources only when the configuration is valid; the `.sql` models only when both are, since the
/// configuration declares the tables they may read.
/// When none of them is an error, the columns no run carries are looked for (MG-REQ-0604.3).
/// Each diagnostic with a line carries the text of that line when its file can be read.
/// When none of them is an error, it also returns the guarantee of each gold table, in model
/// order (MG-REQ-0522.1).
///
/// # Errors
///
/// Fails when the project cannot be found or read, or a bundled schema is broken.
pub(crate) fn validate(
    ports: &Ports<'_>,
    run_id: &str,
) -> Result<(Vec<Diagnostic>, Vec<GoldGuarantee>), CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let (layout, configuration) = stage_1(ports, &root, &mut diagnostics)?;
    if configuration.is_some() {
        diagnostics.extend(secret_files(ports, &root)?);
        if let Some(read) = whole_project(ports, &root, run_id, &mut diagnostics)
            // MG-REQ-1323, MG-REQ-0604.3: `MG-0718` and the types of the columns need a clean
            // project.
            && diagnostics.iter().all(|found| found.warning)
        {
            diagnostics.extend(fresh_without_raw(&read));
            diagnostics.extend(uncarried(ports, read)?);
        }
    }
    for diagnostic in &mut diagnostics {
        diagnostic.source = source_line(ports.files, &root, diagnostic);
    }
    let clean = configuration.is_some() && diagnostics.iter().all(|found| found.warning);
    let guarantees = match &layout {
        Some(layout) if clean => gold_guarantees(layout),
        _ => Vec::new(),
    };
    Ok((diagnostics, guarantees))
}

/// The diagnostics of the columns of `read`, whose configuration is that of every environment,
/// that no run of its environment can carry (MG-REQ-0604.3).
fn uncarried(ports: &Ports<'_>, read: ReadProject) -> Result<Vec<Diagnostic>, CommandError> {
    let ports = &ports.cycle();
    // The environment was checked before the command started (MG-REQ-1206.3).
    let view =
        ProjectView::of(ports, read).map_err(|error| CommandError::Internal(error.to_string()))?;
    Ok(uncarried_columns(ports, &view.read, false))
}

/// The diagnostic of each secret file the project at `root` names that gives no value, at
/// the line of its reference (MG-REQ-1354.3). The value read is dropped at once.
fn secret_files(ports: &Ports<'_>, root: &Path) -> Result<Vec<Diagnostic>, CommandError> {
    let places = ports.secrets(root);
    let mut found = Vec::new();
    for used in mergus_upkeep::references(ports.files, root)? {
        let SecretForm::File(path) = &used.form else {
            continue;
        };
        let reference = Reference::File(path.clone());
        if let Err(error) = places.origin(&reference, &used.key) {
            found.push(Diagnostic {
                location: Some(Location {
                    file: used.path,
                    line: Some(used.line),
                    column: None,
                }),
                ..secret_diagnostic(&error)
            });
        }
    }
    Ok(found)
}

/// Runs the checks of stage 1 that read only the files of the project at `root` and adds
/// their problems to `diagnostics`; returns its layout and its configuration, each when it is
/// valid. No secret is resolved and no process started.
///
/// # Errors
///
/// Fails when a file of the project cannot be read, or a bundled schema is broken.
pub(crate) fn stage_1(
    ports: &Ports<'_>,
    root: &Path,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(Option<Layout>, Option<Configuration>), CommandError> {
    let layout = collect(read_layout(ports.files, root), diagnostics)?;
    let configuration = collect(read_configuration(ports.files, root), diagnostics)?;
    let mut options = None;
    if let Some(layout) = &layout {
        options = collect(read_model_options(ports.files, root, layout), diagnostics)?;
        if let Some(options) = &options {
            collect(model_tests(options, ports.sql_parser), diagnostics)?;
        }
    }
    if let Some(configuration) = &configuration {
        let problems = check_storage(ports.files, root, configuration)
            .map_err(|error| CommandError::Unreadable(error.to_string()))?;
        diagnostics.extend(problems.iter().map(storage_diagnostic));
        let problems = check_sources(ports.files, root, configuration)
            .map_err(|error| CommandError::Unreadable(error.to_string()))?;
        diagnostics.extend(problems.iter().map(source_diagnostic));
    }
    if let (Some(layout), Some(configuration)) = (&layout, &configuration) {
        let project = (layout, configuration, options.as_deref());
        let (known, _) = known_names(ports, root, project, diagnostics)?;
        let checked = check_sql_models(ports.files, root, layout, &known, ports.sql_parser);
        collect(checked, diagnostics)?;
    }
    Ok((layout, configuration))
}

/// What the models of the project at `root`, with its layout, its configuration and the
/// options of its models when they are valid, may name, and
/// its macros. Adds to `diagnostics` the problems of
/// its macros, read in an in-memory session that holds no data (MG-REQ-0641), and of what is
/// named like a parameter (MG-REQ-0693.3): without the project's Python, no `.py` step.
///
/// # Errors
///
/// Fails when a file of the project cannot be read or the session does not start.
pub(crate) fn known_names(
    ports: &Ports<'_>,
    root: &Path,
    (layout, configuration, options): (&Layout, &Configuration, Option<&[ModelOptions]>),
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(KnownTables, Macros), CommandError> {
    let macros = match ports.database {
        Some(database) => {
            let read = read_macros(ports.files, root, database, ports.sql_parser);
            collect(read, diagnostics)?
        }
        None => Some(Macros::default()),
    };
    let unread = macros.is_none();
    let macros = macros.unwrap_or_default();
    let named = parameter_name_problems(layout, configuration, &[], &macros);
    diagnostics.extend(named.iter().map(project_diagnostic));
    let known = KnownTables::new(layout, configuration).with_macros(&macros);
    let known = if unread {
        known.with_unread_macros()
    } else {
        known
    };
    let known = match options {
        Some(options) => known.with_options(options),
        None => known,
    };
    Ok((known, macros))
}

/// Reads the whole project at `root`, its `.py` models with the project's Python, and adds
/// to `diagnostics` each problem they do not have yet: those of the `.py` models and of
/// `lib/` among them (MG-REQ-0687). When it reads, adds the Python functions its models apply
/// to rows (MG-REQ-0689), and returns the project. When the Python cannot be started, the
/// warning `MG-0719` comes first, and the `.py` models are not read (MG-REQ-0731.5).
pub(crate) fn whole_project(
    ports: &Ports<'_>,
    root: &Path,
    run_id: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ReadProject> {
    let python = crate::commands::freshness::project_python(ports, root, run_id)
        .map_err(|warning| diagnostics.push(*warning))
        .ok()
        .flatten();
    let read_ports = mergus_cycle::ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: python.as_deref(),
        database: ports.database,
    };
    match mergus_cycle::read_project(&read_ports, root) {
        Ok(read) => {
            diagnostics.extend(read.warnings.iter().map(warning_diagnostic));
            Some(read)
        }
        Err(ReadError::Invalid(files)) => {
            for error in files.iter().flat_map(|file| &file.errors) {
                let problem = project_diagnostic(error);
                if !diagnostics.contains(&problem) {
                    diagnostics.push(problem);
                }
            }
            None
        }
        // What cannot be read is reported by the checks before this one, or by the command
        // that needs it.
        Err(ReadError::Unreadable(_)) => None,
    }
}

/// The warning `MG-0718` of each gold model of `read` with `fresh` that reads no raw table,
/// located at its file (MG-REQ-0731.3).
fn fresh_without_raw(read: &ReadProject) -> impl Iterator<Item = Diagnostic> {
    mergus_publish::fresh_without_raw(read)
        .into_iter()
        .map(|(model, path)| Diagnostic {
            location: Some(Location {
                file: path,
                line: Some(1),
                column: None,
            }),
            ..Diagnostic::warning_of_code(
                mergus_publish::FRESH_WITHOUT_RAW,
                format!(
                    "model `{model}` has `fresh` and reads no raw table, so the target has no \
                     effect: it is never due and never in breach"
                ),
            )
        })
}

/// `mergus validate`: the diagnostics of stage 1, then the guarantee of each gold table, as
/// a line after the diagnostics or, with `--json`, as a warning when it is not Verified
/// (MG-REQ-0522).
pub(crate) fn validate_command(
    ports: &Ports<'_>,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let begin = ports.clock.monotonic().elapsed();
    let (mut diagnostics, guarantees) = validate(ports, output.run_id())
        .unwrap_or_else(|error| (vec![Diagnostic::from(&error)], Vec::new()));
    let end = ports.clock.monotonic().elapsed();
    output.stage(1, end.saturating_sub(begin))?;
    for table in &guarantees {
        if output.json() {
            diagnostics.extend(table.warning());
        } else {
            output.after_diagnostics(table.line());
        }
    }
    Ok(diagnostics)
}

/// The code of the warning of a gold table that is not Verified (MG-REQ-0522.4).
const NOT_VERIFIED: &str = "MG-0509";

/// The guarantee of one gold table (MG-REQ-0522).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GoldGuarantee {
    /// The published name, `gold.<schema>.<table>`.
    table: String,
    /// The file of its model, relative to the project root.
    file: String,
    level: TableLevel,
    guarantee: Guarantee,
}

impl GoldGuarantee {
    /// The guarantee of `table`, computed by `file`, at `level`.
    pub(crate) fn new(table: &str, file: &str, level: TableLevel) -> Self {
        Self {
            table: table.to_owned(),
            file: file.to_owned(),
            level,
            guarantee: guarantee(level),
        }
    }

    /// `guarantee <table>: <Guarantee> (level <level>)`, and `: <reason>` when it is not
    /// Verified (MG-REQ-0522.2, MG-REQ-0522.3).
    pub(crate) fn line(&self) -> String {
        let line = format!(
            "guarantee {}: {} (level {})",
            self.table,
            self.guarantee,
            level_name(self.level)
        );
        match self.guarantee.reason() {
            Some(reason) => format!("{line}: {reason}"),
            None => line,
        }
    }

    /// The warning of `--json` for a table that is not Verified, located at the first line of
    /// its model; `None` for a Verified table (MG-REQ-0522.4).
    pub(crate) fn warning(&self) -> Option<Diagnostic> {
        self.guarantee.reason()?;
        Some(Diagnostic {
            location: Some(Location {
                file: self.file.clone(),
                line: Some(1),
                column: None,
            }),
            ..Diagnostic::warning_of_code(NOT_VERIFIED, self.line())
        })
    }
}

/// The guarantee of every gold model of `layout`, in model order. Every gold table is a copy
/// written by the adapter of the `[gold]` profile (MG-REQ-0522.1).
fn gold_guarantees(layout: &Layout) -> Vec<GoldGuarantee> {
    let level = table_level(&gold_capabilities(), TableMode::Copy);
    layout
        .models
        .iter()
        .filter_map(|model| {
            let table = model.published_name()?;
            Some(GoldGuarantee::new(&table, &model.path, level))
        })
        .collect()
}

/// The level as the manifest writes it.
fn level_name(level: TableLevel) -> &'static str {
    match level {
        TableLevel::A => "A",
        TableLevel::AExt => "A-ext",
        TableLevel::B => "B",
        TableLevel::C => "C",
        TableLevel::CPlus => "C+",
        TableLevel::F => "F",
    }
}

/// The text of the line of the location of `diagnostic`, without its line ending; `None`
/// when it has no line or its file cannot be read as UTF-8.
pub(crate) fn source_line(
    files: &dyn FileSystem,
    root: &Path,
    diagnostic: &Diagnostic,
) -> Option<String> {
    let at = diagnostic.location.as_ref()?;
    let line = at.line?;
    let bytes = files.read(&root.join(&at.file)).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    text.lines()
        .nth(line.checked_sub(1)?)
        .map(|line| line.trim_end_matches('\r').to_owned())
}

/// Returns the value of a check, or adds its problems to `diagnostics`.
pub(crate) fn collect<T>(
    result: Result<T, LayoutError>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Option<T>, CommandError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(LayoutError::Invalid(problems)) => {
            diagnostics.extend(problems.iter().map(project_diagnostic));
            Ok(None)
        }
        Err(LayoutError::Port(error)) => Err(CommandError::Unreadable(error.to_string())),
        Err(error @ LayoutError::Schema(_)) => Err(CommandError::Internal(error.to_string())),
    }
}
