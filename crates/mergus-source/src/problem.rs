//! The problems of a source file.

use std::fmt;

use crate::{Mode, SourceKind};

/// Whether a problem fails validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Validation fails.
    Error,
    /// Validation passes; the problem is reported.
    Warning,
}

/// A problem of a source file. Paths are relative to the project root, separated by `/`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SourceProblem {
    /// An incremental table declares no `key` (MG-REQ-0414).
    #[error(
        "`{path}` line {line}: table `{table}` of source `{source_name}` is incremental but \
         declares no `key`"
    )]
    IncrementalWithoutKey {
        /// The path of the source file.
        path: String,
        /// The line of `incremental`, from 1.
        line: usize,
        /// The source name.
        source_name: String,
        /// The table name.
        table: String,
    },
    /// A `connect` or `live` source, or a `copy` source of `kind = "database"`, declares no
    /// `engine` or one its kind and mode do not allow, or another `copy` source declares one
    /// (MG-REQ-0409).
    #[error(
        "`{path}` line {line}: source `{source_name}` {}",
        engine_problem(*kind, *mode, engine.as_deref())
    )]
    EngineNotAllowed {
        /// The path of the source file.
        path: String,
        /// The line of `engine`; when there is no `engine`, of `kind` for a `copy` source and
        /// of `mode` otherwise; from 1.
        line: usize,
        /// The source name.
        source_name: String,
        /// The kind of the source.
        kind: SourceKind,
        /// The mode of the source.
        mode: Mode,
        /// The declared engine, if any.
        engine: Option<String>,
    },
    /// An incremental table declares no `deletes`: deletes in the source will not be seen
    /// (MG-REQ-0416). A warning.
    #[error(
        "`{path}` line {line}: table `{table}` of source `{source_name}` is incremental but \
         declares no `deletes`; rows deleted in the source will not be seen"
    )]
    NoDeletePolicy {
        /// The path of the source file.
        path: String,
        /// The line of `incremental`, from 1.
        line: usize,
        /// The source name.
        source_name: String,
        /// The table name.
        table: String,
    },
    /// A table declares a delete detection it cannot run: `compare` without `key`, or
    /// `delete_window` without `incremental` (MG-REQ-0415.4).
    #[error(
        "`{path}` line {line}: table `{table}` of source `{source_name}` declares `{option}` \
         but {}",
        delete_problem(option)
    )]
    DeletesNotRunnable {
        /// The path of the source file.
        path: String,
        /// The line of the option, from 1.
        line: usize,
        /// The source name.
        source_name: String,
        /// The table name.
        table: String,
        /// `deletes` for `compare` without `key`, `delete_window` without `incremental`.
        option: &'static str,
    },
    /// A key of `[pii]` names no declared table of the source (MG-REQ-1031.1).
    #[error(
        "`{path}` line {line}: `[pii]` key `{key}` of source `{source_name}` names table \
         `{table}`, which the source does not declare under `[tables]`"
    )]
    PiiUnknownTable {
        /// The path of the source file.
        path: String,
        /// The line of the key, from 1.
        line: usize,
        /// The source name.
        source_name: String,
        /// The key, `<table>.<column>`.
        key: String,
        /// The table it names.
        table: String,
    },
    /// A `[pii]` key blocks or pseudonymizes the key, incremental or delete column of its
    /// table (MG-REQ-1031.4).
    #[error(
        "`{path}` line {line}: `[pii]` key `{key}` of source `{source_name}` blocks or \
         pseudonymizes column `{column}`, the {role} of table `{table}`; Mergus needs the \
         real values of that column to resume a load, to find new rows and to detect deletes"
    )]
    PiiOnStructuralColumn {
        /// The path of the source file.
        path: String,
        /// The line of the key, from 1.
        line: usize,
        /// The source name.
        source_name: String,
        /// The key, `<table>.<column>`.
        key: String,
        /// The table.
        table: String,
        /// The column.
        column: String,
        /// What Mergus uses it for: `key`, `incremental column` or `delete column`.
        role: &'static str,
    },
    /// A `[pii]` key blocks or pseudonymizes a column of a source that is not copied into
    /// raw (MG-REQ-1031.5).
    #[error(
        "`{path}` line {line}: `[pii]` key `{key}` of source `{source_name}` blocks or \
         pseudonymizes a column, but the source declares `{how}` and is not copied into raw, \
         so the decision would not be applied; set `mode = \"copy\"` and `raw = true`"
    )]
    PiiNotCopied {
        /// The path of the source file.
        path: String,
        /// The line of the key, from 1.
        line: usize,
        /// The source name.
        source_name: String,
        /// The key, `<table>.<column>`.
        key: String,
        /// How the source is not copied: `mode = "connect"`, `mode = "live"` or
        /// `raw = false`.
        how: &'static str,
    },
}

/// Why the delete detection named by `option` cannot run.
fn delete_problem(option: &str) -> &'static str {
    if option == "deletes" {
        "no `key`; `compare` compares the keys of the source with raw"
    } else {
        "no `incremental`; the window is counted on a date or time incremental column"
    }
}

/// What is wrong with the engine of a source of `kind` read in `mode`.
fn engine_problem(kind: SourceKind, mode: Mode, engine: Option<&str>) -> String {
    let engines = allowed(kind, mode);
    match (mode, engine) {
        (Mode::Copy, _) if engines.is_empty() => {
            format!("declares `engine`, which a `{kind}` source in `copy` mode must not declare")
        }
        (Mode::Copy, None) => format!(
            "is a `{kind}` source but declares no `engine`; a `{kind}` source in `copy` mode \
             allows {engines}"
        ),
        (_, None) => {
            format!("is read in `{mode}` mode but declares no `engine`; `{mode}` allows {engines}")
        }
        (_, Some(engine)) => format!(
            "is read in `{mode}` mode on engine `{engine}`, which it does not allow; `{mode}` \
             allows {engines}"
        ),
    }
}

/// The engines of a source of `kind` read in `mode`, quoted and joined.
fn allowed(kind: SourceKind, mode: Mode) -> String {
    let names: Vec<String> = mode
        .engines_for(kind)
        .iter()
        .map(|name| format!("`{name}`"))
        .collect();
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

impl SourceProblem {
    /// Returns the `MG-####` code of the problem (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::IncrementalWithoutKey { .. } => "MG-0401",
            Self::EngineNotAllowed { .. } => "MG-0402",
            Self::NoDeletePolicy { .. } => "MG-0403",
            Self::DeletesNotRunnable { .. } => "MG-0413",
            Self::PiiUnknownTable { .. } => "MG-1004",
            Self::PiiOnStructuralColumn { .. } => "MG-1006",
            Self::PiiNotCopied { .. } => "MG-1007",
        }
    }

    /// Returns whether the problem fails validation.
    #[must_use]
    pub fn severity(&self) -> Severity {
        match self {
            Self::IncrementalWithoutKey { .. }
            | Self::EngineNotAllowed { .. }
            | Self::DeletesNotRunnable { .. }
            | Self::PiiUnknownTable { .. }
            | Self::PiiOnStructuralColumn { .. }
            | Self::PiiNotCopied { .. } => Severity::Error,
            Self::NoDeletePolicy { .. } => Severity::Warning,
        }
    }

    /// Returns the path of the source file, relative to the project root.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::IncrementalWithoutKey { path, .. }
            | Self::EngineNotAllowed { path, .. }
            | Self::NoDeletePolicy { path, .. }
            | Self::DeletesNotRunnable { path, .. }
            | Self::PiiUnknownTable { path, .. }
            | Self::PiiOnStructuralColumn { path, .. }
            | Self::PiiNotCopied { path, .. } => path,
        }
    }

    /// Returns the line of the source file that caused the problem, from 1.
    #[must_use]
    pub fn line(&self) -> usize {
        match self {
            Self::IncrementalWithoutKey { line, .. }
            | Self::EngineNotAllowed { line, .. }
            | Self::NoDeletePolicy { line, .. }
            | Self::DeletesNotRunnable { line, .. }
            | Self::PiiUnknownTable { line, .. }
            | Self::PiiOnStructuralColumn { line, .. }
            | Self::PiiNotCopied { line, .. } => *line,
        }
    }

    /// Returns the key that caused the problem, dotted from the root of the file.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::IncrementalWithoutKey { table, .. } | Self::NoDeletePolicy { table, .. } => {
                format!("tables.{table}.incremental")
            }
            Self::DeletesNotRunnable { table, option, .. } => format!("tables.{table}.{option}"),
            Self::PiiUnknownTable { key, .. }
            | Self::PiiOnStructuralColumn { key, .. }
            | Self::PiiNotCopied { key, .. } => format!("pii.\"{key}\""),
            Self::EngineNotAllowed {
                engine: None,
                mode: Mode::Copy,
                ..
            } => "kind".to_owned(),
            Self::EngineNotAllowed { engine: None, .. } => "mode".to_owned(),
            Self::EngineNotAllowed { .. } => "engine".to_owned(),
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Error => "error",
            Self::Warning => "warning",
        })
    }
}
