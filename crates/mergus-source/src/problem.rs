//! The problems of a source file.

use mergus_contracts::{Text, Told, displayed, text};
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
        role: Text,
    },
    /// A `[pii]` key blocks or pseudonymizes a column of a source that is not copied into
    /// raw (MG-REQ-1031.5).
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
fn delete_problem(option: &str) -> Text {
    if option == "deletes" {
        text!("source-delete-no-key")
    } else {
        text!("source-delete-no-incremental")
    }
}

/// What is wrong with the engine of a source of `kind` read in `mode`.
fn engine_problem(kind: SourceKind, mode: Mode, engine: Option<&str>) -> Text {
    let engines = allowed(kind, mode);
    let none = mode.engines_for(kind).is_empty();
    let shown = (kind.to_string(), mode.to_string());
    match (mode, engine) {
        (Mode::Copy, _) if none => {
            text!("source-engine-forbidden", kind = shown.0)
        }
        (Mode::Copy, None) => text!("source-engine-missing-copy", kind = shown.0, engines),
        (_, None) => {
            text!("source-engine-missing", mode = shown.1, engines)
        }
        (_, Some(engine)) => text!("source-engine-refused", mode = shown.1, engine, engines),
    }
}

/// The engines of a source of `kind` read in `mode`, quoted and joined.
fn allowed(kind: SourceKind, mode: Mode) -> Text {
    let names: Vec<String> = mode
        .engines_for(kind)
        .iter()
        .map(|name| format!("`{name}`"))
        .collect();
    match names.split_last() {
        Some((last, [])) => Text::verbatim(last),
        Some((last, rest)) => text!("source-or", others = rest.join(", "), last),
        None => Text::verbatim(""),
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

impl Told for SourceProblem {
    // size: one table: the message of each error
    fn text(&self) -> Text {
        match self {
            Self::IncrementalWithoutKey {
                path,
                line,
                source_name,
                table,
            } => text!(
                "source-incremental-without-key",
                path,
                line,
                table,
                source_name
            ),
            Self::EngineNotAllowed {
                path,
                line,
                source_name,
                kind,
                mode,
                engine,
            } => text!(
                "source-engine-not-allowed",
                path,
                line,
                source_name,
                problem = engine_problem(*kind, *mode, engine.as_deref())
            ),
            Self::NoDeletePolicy {
                path,
                line,
                source_name,
                table,
            } => text!("source-no-delete-policy", path, line, table, source_name),
            Self::DeletesNotRunnable {
                path,
                line,
                source_name,
                table,
                option,
            } => text!(
                "source-deletes-refused",
                path,
                line,
                table,
                source_name,
                option,
                problem = delete_problem(option)
            ),
            Self::PiiUnknownTable {
                path,
                line,
                source_name,
                key,
                table,
            } => text!(
                "source-pii-unknown-table",
                path,
                line,
                key,
                source_name,
                table
            ),
            Self::PiiOnStructuralColumn {
                path,
                line,
                source_name,
                key,
                table,
                column,
                role,
            } => text!(
                "source-pii-on-structural-column",
                path,
                line,
                key,
                source_name,
                column,
                role,
                table
            ),
            Self::PiiNotCopied {
                path,
                line,
                source_name,
                key,
                how,
            } => text!("source-pii-not-copied", path, line, key, source_name, how),
        }
    }
}

displayed!(SourceProblem);

impl fmt::Display for Severity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Error => "error",
            Self::Warning => "warning",
        })
    }
}
