//! `mergus validate`: every check of `mergus-project`, every problem in one pass, nothing
//! written (MG-REQ-1345).

use std::path::Path;

use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_ports::FileSystem;
use mergus_project::{
    Layout, LayoutError, check_sql_models, read_configuration, read_layout, read_model_options,
};
use mergus_runtime::{
    Guarantee, TableMode, check_storage, gold_capabilities, guarantee, table_level,
};
use mergus_source::check_sources;

use crate::diagnostic::{Diagnostic, Location};
use crate::error::CliError;
use crate::project;
use crate::run::Ports;

/// Runs stage 1 on the project found from the current directory and returns every
/// diagnostic: those of the layout, then of the configuration, then of the folder options,
/// then of the storage of the zones by `mergus-runtime` (MG-REQ-0501), then of the sources by
/// `mergus-source` (MG-REQ-0409, MG-REQ-0414, MG-REQ-0416), then of the
/// `.sql` models, parsed by DuckDB through `ports.sql_parser` (MG-REQ-0193). The folder options
/// are checked only when the layout is valid, since they name its models; the storage and the
/// sources only when the configuration is valid; the `.sql` models only when both are, since the
/// configuration declares the tables they may read.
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
) -> Result<(Vec<Diagnostic>, Vec<GoldGuarantee>), CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let layout = collect(read_layout(ports.files, &root), &mut diagnostics)?;
    let configuration = collect(read_configuration(ports.files, &root), &mut diagnostics)?;
    if let Some(layout) = &layout {
        collect(
            read_model_options(ports.files, &root, layout),
            &mut diagnostics,
        )?;
    }
    if let Some(configuration) = &configuration {
        let problems = check_storage(ports.files, &root, configuration)
            .map_err(|error| CliError::Unreadable(error.to_string()))?;
        diagnostics.extend(problems.iter().map(Diagnostic::of_storage));
        let problems = check_sources(ports.files, &root, configuration)
            .map_err(|error| CliError::Unreadable(error.to_string()))?;
        diagnostics.extend(problems.iter().map(Diagnostic::of_source));
    }
    if let (Some(layout), Some(configuration)) = (&layout, &configuration) {
        collect(
            check_sql_models(ports.files, &root, layout, configuration, ports.sql_parser),
            &mut diagnostics,
        )?;
    }
    if configuration.is_some() {
        // MG-REQ-1323: `MG-0719` comes with the errors too; `MG-0718` needs a clean project.
        let clean = diagnostics.iter().all(|found| found.warning);
        diagnostics.extend(fresh_without_raw(ports, &root, (run_id, clean)));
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

/// The warning `MG-0718` of each gold model with `fresh` that reads no raw table, located at
/// its file (MG-REQ-0731.3); none when the project is not `clean` or stage 1 does not read it. The project's
/// Python reads its `.py` models; when it cannot be started, the warning `MG-0719` comes
/// first, and no table whose lineage passes through a `.py` model is checked
/// (MG-REQ-0731.5).
fn fresh_without_raw(
    ports: &Ports<'_>,
    root: &std::path::Path,
    (run_id, clean): (&str, bool),
) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    let python = crate::freshness::project_python(ports, root, run_id)
        .map_err(|warning| found.push(*warning))
        .ok()
        .flatten();
    if !clean {
        return found;
    }
    let read_ports = mergus_runtime::ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: python.as_deref(),
        database: ports.database,
    };
    let Ok(read) = mergus_runtime::read_project(&read_ports, root) else {
        return found;
    };
    found.extend(
        mergus_runtime::fresh_without_raw(&read)
            .into_iter()
            .map(|(model, path)| Diagnostic {
                location: Some(crate::diagnostic::Location {
                    file: path,
                    line: Some(1),
                    column: None,
                }),
                ..Diagnostic::warning_of_code(
                    mergus_runtime::FRESH_WITHOUT_RAW,
                    format!(
                        "model `{model}` has `fresh` and reads no raw table, so the target has no \
                     effect: it is never due and never in breach"
                    ),
                )
            }),
    );
    found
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
fn source_line(files: &dyn FileSystem, root: &Path, diagnostic: &Diagnostic) -> Option<String> {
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
) -> Result<Option<T>, CliError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(LayoutError::Invalid(problems)) => {
            diagnostics.extend(problems.iter().map(Diagnostic::of_project));
            Ok(None)
        }
        Err(LayoutError::Port(error)) => Err(CliError::Unreadable(error.to_string())),
        Err(error @ LayoutError::Schema(_)) => Err(CliError::Internal(error.to_string())),
    }
}
