//! `mergus validate`: every check of `mergus-project`, every problem in one pass, nothing
//! written (MG-REQ-1345).

use std::path::Path;
use std::time::Duration;

use crate::commands::diagnostic::source_diagnostic;
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_cycle::{
    ReadError, check_places, project_diagnostic, secret_diagnostic, warning_diagnostic,
};
use mergus_ops::long_loads;
use mergus_ports::FileSystem;
use mergus_project::{
    Configuration, Layout, LayoutError, Model, ReadProject, SecretForm, Source, key_line,
    read_configuration, read_layout, read_model_options,
};
use mergus_publish::{Guarantee, TableMode, gold_capabilities, guarantee, table_level};
use mergus_quality::model_tests;
use mergus_security::Reference;
use mergus_source::{check_sources, declared_tables};

use crate::commands::error::CommandError;
use crate::commands::ops::settings;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use mergus_contracts::{Diagnostic, Location, Text, Told, text};

/// Runs stage 1 on the project found from the current directory and returns every
/// diagnostic: those of the layout, then of the configuration, then of the folder options
/// and of the tests of the models (MG-REQ-0806.7),
/// then of the sources by
/// `mergus-source` (MG-REQ-0409, MG-REQ-0414, MG-REQ-0416), then of the secret
/// files (MG-REQ-1354.3), then those of the project read as a run reads it: the SQL of its
/// models, parsed and prepared by DuckDB, and its Python among them. The folder options
/// are checked only when the layout is valid, since they name its models; the
/// sources only when the configuration is valid.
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
    if let Some(configuration) = &configuration {
        diagnostics.extend(secret_files(ports, &root)?);
        diagnostics.extend(long_without_key(ports, &root, configuration));
    }
    if let Some(read) = whole_project(ports, (&root, layout.as_ref()), run_id, &mut diagnostics)
        // MG-REQ-1323: `MG-0718` needs a clean project.
        && diagnostics.iter().all(|found| found.warning)
    {
        diagnostics.extend(fresh_without_raw(&read));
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

/// The code of a table without `key` whose load takes long (MG-REQ-0469.3).
const LONG_WITHOUT_KEY: &str = "MG-0430";

/// The least time that a load takes long: a person waits for it again when it is interrupted.
const LONG: Duration = Duration::from_mins(10);

/// The warning of each table of a database without `key` whose last load took [`LONG`] or more:
/// when a load of it is interrupted, the next one begins again (MG-REQ-0469.3). Operations that
/// cannot be read say nothing.
fn long_without_key(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Vec<Diagnostic> {
    let databases = configuration.sources.iter();
    let databases = databases.filter(|source| source.file.value["kind"] == "database");
    let without: Vec<(&Source, String)> = databases
        .flat_map(|source| {
            let tables = declared_tables(source).into_iter();
            let tables = tables.filter(|table| table.key.is_empty());
            tables.map(move |table| (source, table.name))
        })
        .collect();
    if without.is_empty() {
        return Vec::new();
    }
    let long = ports.operations().ok().and_then(|database| {
        let settings = settings(ports, root).ok()?;
        long_loads(database, ports.files, &settings, (ports.env, LONG)).ok()
    });
    let long = long.unwrap_or_default();
    let found = without.into_iter();
    let found =
        found.filter(|(source, table)| long.contains(&(source.name.clone(), table.clone())));
    found
        .map(|(source, table)| {
            let text = ports.files.read(&root.join(&source.file.path)).ok();
            let text = text.and_then(|bytes| String::from_utf8(bytes).ok());
            let line = text.and_then(|text| key_line(&text, &["tables", &table]));
            let message = text!(
                "runtime-long-without-key",
                table,
                source = &source.name,
                minutes = LONG.as_secs() / 60
            );
            Diagnostic {
                location: Some(Location::at(&source.file.path, line.or(Some(1)))),
                ..Diagnostic::warning_of_code(LONG_WITHOUT_KEY, message)
            }
        })
        .collect()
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
    if let Some(layout) = &layout {
        let options = collect(read_model_options(ports.files, root, layout), diagnostics)?;
        if let Some(options) = &options {
            collect(model_tests(options, ports.sql_parser), diagnostics)?;
        }
    }
    if let Some(configuration) = &configuration {
        // MG-REQ-0528, MG-REQ-0532.2, MG-REQ-0538.4: where the parts of the project are.
        diagnostics.extend(check_places(ports.files, root, configuration));
        let problems = check_sources(ports.files, root, configuration)
            .map_err(|error| CommandError::Unreadable(error.text()))?;
        diagnostics.extend(problems.iter().map(source_diagnostic));
    }
    Ok((layout, configuration))
}

/// Reads the whole project at `root`, of the layout `layout` when it has a valid one, its `.py` models with the project's Python, and adds
/// to `diagnostics` each problem they do not have yet: those of the `.py` models and of
/// `lib/` among them (MG-REQ-0687). When it reads, adds the Python functions its models apply
/// to rows (MG-REQ-0689), and returns the project. When the Python cannot be started, the
/// warning `MG-0719` comes first, and the `.py` models are not read (MG-REQ-0731.5).
pub(crate) fn whole_project(
    ports: &Ports<'_>,
    (root, layout): (&Path, Option<&Layout>),
    run_id: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ReadProject> {
    let python = crate::commands::freshness::python_of(ports, (root, layout), run_id)
        .map_err(|warning| diagnostics.push(*warning))
        .ok()
        .flatten();
    let read_ports = mergus_cycle::ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: python.as_deref(),
        database: ports.database,
    };
    match mergus_cycle::read_laid_out(&read_ports, root, layout.cloned()) {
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
                text!("runtime-fresh-without-raw", model),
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
    /// The published name, that of its model.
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
    pub(crate) fn line(&self) -> Text {
        let guarantee = text!(
            "runtime-guarantee",
            table = &self.table,
            guarantee = self.guarantee.to_string(),
            level = level_name(self.level)
        );
        match self.guarantee.reason() {
            Some(reason) => text!("runtime-guarantee-because", guarantee, reason),
            None => guarantee,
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
/// written by the DuckLake adapter (MG-REQ-0522.1).
fn gold_guarantees(layout: &Layout) -> Vec<GoldGuarantee> {
    let level = table_level(&gold_capabilities(), TableMode::Copy);
    layout
        .models
        .iter()
        .filter_map(|model| {
            let is_published = Model::is_published(&model.name);
            is_published.then(|| GoldGuarantee::new(&model.name, &model.path, level))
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
        Err(LayoutError::Port(error)) => Err(CommandError::Unreadable(error.text())),
        Err(error @ LayoutError::Schema(_)) => Err(CommandError::Internal(error.text())),
    }
}
