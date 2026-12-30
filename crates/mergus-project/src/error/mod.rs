//! The errors of reading a project.

// size: every problem of a configuration file is a variant of one enum

use mergus_contracts::{Text, Told, displayed, text};
use std::fmt;

use mergus_ports::PortError;

use crate::pauta::Fault;

mod access;
mod python;
mod warning;

pub use python::PythonModelError;
pub use warning::ProjectWarning;

/// The kind of a name checked by MG-REQ-0305.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameKind {
    /// A source: the stem of a `code/sources/*.toml` file.
    Source,
    /// A seed: the stem of a `code/seeds/*.csv` file.
    Seed,
}

impl fmt::Display for NameKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Source => "source",
            Self::Seed => "seed",
        })
    }
}

/// A problem of the project. Paths are relative to the project root, separated by `/`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProjectError {
    /// A name is not a lowercase identifier (MG-REQ-0305).
    InvalidName {
        /// What the name names.
        kind: NameKind,
        /// The name given.
        name: String,
        /// The path of the file or directory that carries the name.
        path: String,
        /// The valid name of MG-REQ-0360.
        suggestion: String,
    },
    /// A configuration file is not TOML 1.0 (MG-REQ-0316).
    InvalidToml {
        /// The path of the file.
        path: String,
        /// The line of the problem, from 1.
        line: usize,
        /// What the parser found.
        message: Text,
    },
    /// A key is not in the schema of its file (MG-REQ-0316, MG-REQ-0364).
    UnknownKey {
        /// The path of the file.
        path: String,
        /// The line of the key, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
        /// The closest key allowed at that place (MG-REQ-0359).
        suggestion: Option<String>,
        /// For a key that a former version had, what says it now (MG-REQ-0391.2).
        instead: Option<Text>,
    },
    /// A value has the wrong type, is invalid, or a required key is missing (MG-REQ-0316).
    InvalidValue {
        /// The path of the file.
        path: String,
        /// The line of the value, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
        /// What the schema expects.
        message: Text,
        /// The closest allowed value (MG-REQ-0359).
        suggestion: Option<String>,
    },
    /// A test of a model is not valid: `mergus-quality`, which reads the tests, gives its code
    /// and its message (MG-REQ-0806.7).
    InvalidTest {
        /// The path of the file.
        path: String,
        /// The line of the test, from 1.
        line: usize,
        /// The `MG-####` code.
        code: &'static str,
        /// What is wrong.
        message: Text,
    },
    /// A string value contains `${`, `{{` or `{%` (MG-REQ-0364).
    Expression {
        /// The path of the file.
        path: String,
        /// The line of the value, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
    },
    /// A string value is a literal secret (MG-REQ-0320, MG-REQ-0363). The value is never shown.
    LiteralSecret {
        /// The path of the file.
        path: String,
        /// The line of the value, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
    },
    /// A table that should be a secret reference is not one (MG-REQ-1008.1); its values are
    /// never shown.
    MalformedReference {
        /// The path of the file.
        path: String,
        /// The line of the value, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
    },
    /// A `[schedule]` value or a `[[triggers]]` entry is invalid (MG-REQ-0733.6).
    InvalidSchedule {
        /// The path of `project.toml`.
        path: String,
        /// The line of the key, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
        /// What is wrong and what to change.
        message: Text,
    },
    /// A float is NaN or infinite, which JSON cannot hold (MG-REQ-0365).
    NonFiniteFloat {
        /// The path of the file.
        path: String,
        /// The line of the value, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
    },
    /// A section of a folder `mergus.toml` names no model of its folder (MG-REQ-0331).
    UnknownSection {
        /// The path of the file.
        path: String,
        /// The line of the section, from 1.
        line: usize,
        /// The section name.
        section: String,
        /// The closest model name of the folder (MG-REQ-0331).
        suggestion: Option<String>,
    },
    /// `ids.toml` is not TOML 1.0, or has a table, key or value that MG-REQ-0370.1 does not
    /// allow.
    InvalidIds {
        /// The path of the file.
        path: String,
        /// The line of the problem, from 1.
        line: usize,
        /// The key, dotted from the root of the file, when the problem has one.
        key: Option<String>,
        /// What is wrong.
        message: Text,
    },
    /// Two entries of `ids.toml` have the same identifier (MG-REQ-0370.3).
    DuplicateIdsEntry {
        /// The path of the file.
        path: String,
        /// The line of the later entry, from 1.
        line: usize,
        /// The identifier.
        identifier: String,
        /// The dotted key of the earlier entry.
        first: String,
        /// The dotted key of the later entry.
        second: String,
    },
    /// Two objects resolve to the same identifier (MG-REQ-0371).
    DuplicateIdentifier {
        /// The identifier.
        identifier: String,
        /// The earlier object.
        first: Text,
        /// The path of the file that declares the earlier object.
        first_path: String,
        /// The later object.
        second: Text,
        /// The path of the file that declares the later object.
        path: String,
    },
    /// A `code/seeds/<name>.csv` has no `[seeds.<name>]` in `project.toml` (MG-REQ-0645.2).
    UndeclaredSeed {
        /// The seed name.
        name: String,
        /// The path of the CSV file.
        path: String,
    },
    /// A `[seeds.<name>]` of `project.toml` has no `code/seeds/<name>.csv` (MG-REQ-0645.2).
    SeedWithoutFile {
        /// The seed name.
        name: String,
        /// The path of `project.toml`.
        path: String,
        /// The line of the declaration, from 1.
        line: usize,
    },
    /// A `[seeds.<name>]` has a key other than `columns`, `delimiter` and `header`
    /// (MG-REQ-0645.1, MG-REQ-0645.2).
    UnknownSeedKey {
        /// The path of `project.toml`.
        path: String,
        /// The line of the key, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
        /// The closest allowed key (MG-REQ-0359).
        suggestion: Option<String>,
    },
    /// A seed column has a type that is not a DuckDB column type name as `DESCRIBE` writes
    /// it (MG-REQ-0645.1, MG-REQ-0645.2).
    UnknownSeedType {
        /// The path of `project.toml`.
        path: String,
        /// The line of the column, from 1.
        line: usize,
        /// The key of the column, dotted from the root of the file.
        key: String,
        /// The type given.
        type_name: String,
    },
    /// What a declaration or its code breaks of Pauta (MG-REQ-0600.4).
    Pauta(#[from] Fault),
    /// A `.sql` or `.py` file of `models/` that no declaration names (MG-REQ-0600.2).
    Undeclared {
        /// The path of the file.
        path: String,
        /// The path of the declaration that it lacks.
        declaration: String,
        /// How that declaration begins.
        lines: String,
    },
    /// A file of a form that models had before they were written in Pauta (MG-REQ-0600.3).
    FormerForm {
        /// The path of the file.
        path: String,
        /// The form accepted.
        accepted: Text,
    },
    /// A table is declared in a schema that is not for it (MG-REQ-0387.3).
    WrongSchema {
        /// The path of the declaration.
        path: String,
        /// The line of its name, from 1.
        line: usize,
        /// The name of the table.
        name: String,
        /// The first part of its name.
        schema: String,
        /// Whether it is of an external table, whose schema is `raw`.
        external: bool,
    },
    /// Two connections load a table of one name (MG-REQ-0387.2).
    RepeatedTable {
        /// The path of the later connection.
        path: String,
        /// The line of the table, from 1.
        line: usize,
        /// The name of both, `raw.<table>`.
        name: String,
        /// The earlier connection.
        first: String,
        /// The path of the earlier connection.
        first_path: String,
        /// The later connection.
        second: String,
        /// The table in the later connection.
        table: String,
        /// The name proposed for the later one, without its schema.
        proposed: String,
    },
    /// A problem of a `.py` model (MG-REQ-0612 to MG-REQ-0616).
    Python(#[from] PythonModelError),
}

impl Told for ProjectError {
    // size: one table: the message of each error
    fn text(&self) -> Text {
        match self {
            Self::InvalidName {
                kind,
                name,
                path,
                suggestion,
            } => text!(
                "project-invalid-name",
                kind = kind.to_string(),
                name,
                path,
                suggestion
            ),
            Self::InvalidToml {
                path,
                line,
                message,
            } => text!("project-invalid-toml", path, line, message),
            Self::UnknownKey {
                path,
                line,
                key,
                instead: Some(instead),
                ..
            } => text!("project-former-key", path, line, key, instead),
            Self::UnknownKey {
                path,
                line,
                key,
                suggestion,
                ..
            } => text!("project-unknown-key", path, line, key).suggesting(suggestion.as_deref()),
            Self::InvalidValue {
                path,
                line,
                key,
                message,
                suggestion,
            } => text!("project-invalid-value", path, line, key, message)
                .suggesting(suggestion.as_deref()),
            Self::InvalidTest {
                path,
                line,
                message,
                ..
            } => text!("project-invalid-test", path, line, message),
            Self::Expression { path, line, key } => text!("project-expression", path, line, key),
            Self::LiteralSecret { path, line, key } => {
                text!("project-literal-secret", path, line, key)
            }
            Self::MalformedReference { path, line, key } => {
                text!("project-malformed-reference", path, line, key)
            }
            Self::InvalidSchedule {
                path,
                line,
                key,
                message,
            } => text!("project-invalid-schedule", path, line, key, message),
            Self::NonFiniteFloat { path, line, key } => {
                text!("project-non-finite-float", path, line, key)
            }
            Self::UnknownSection {
                path,
                line,
                section,
                suggestion,
            } => text!("project-unknown-section", path, line, section)
                .suggesting(suggestion.as_deref()),
            Self::InvalidIds {
                path,
                line,
                key,
                message,
            } => text!(
                "project-invalid-ids",
                path,
                line,
                keyed = if key.is_some() { "yes" } else { "no" },
                key = key.as_deref().unwrap_or_default(),
                message
            ),
            Self::DuplicateIdsEntry {
                path,
                line,
                identifier,
                first,
                second,
            } => text!(
                "project-duplicate-ids-entry",
                path,
                line,
                identifier,
                first,
                second
            ),
            Self::DuplicateIdentifier {
                identifier,
                first,
                first_path,
                second,
                path,
            } => text!(
                "project-duplicate-identifier",
                first,
                first_path,
                second,
                path,
                identifier
            ),
            Self::UndeclaredSeed { name, path } => text!("project-undeclared-seed", path, name),
            Self::SeedWithoutFile { name, path, line } => {
                text!("project-seed-without-file", path, line, name)
            }
            Self::UnknownSeedKey {
                path,
                line,
                key,
                suggestion,
            } => {
                text!("project-unknown-seed-key", path, line, key).suggesting(suggestion.as_deref())
            }
            Self::UnknownSeedType {
                path,
                line,
                key,
                type_name,
            } => text!("project-unknown-seed-type", path, line, key, type_name),
            Self::Pauta(fault) => fault.text(),
            Self::Undeclared {
                path,
                declaration,
                lines,
            } => text!("project-undeclared", path, declaration, lines),
            Self::FormerForm { path, accepted } => text!("project-former", path, accepted),
            Self::WrongSchema {
                path,
                line,
                name,
                external: true,
                ..
            } => text!("project-external-schema", path, line, name),
            Self::WrongSchema {
                path,
                line,
                name,
                schema,
                ..
            } => text!("project-wrong-schema", path, line, name, schema),
            Self::RepeatedTable {
                path,
                line,
                name,
                first,
                first_path,
                second,
                table,
                proposed,
            } => text!(
                "project-repeated-table",
                path,
                line,
                name,
                first,
                first_path,
                second,
                table,
                proposed
            ),
            Self::Python(error) => error.text(),
        }
    }
}

displayed!(ProjectError);

/// Why a project layout could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LayoutError {
    /// The file system port failed.
    Port(#[from] PortError),
    /// A bundled configuration schema cannot be compiled: a defect of Mergus itself.
    Schema(&'static str),
    /// The project has problems, every one of them, in walking order.
    Invalid(Vec<ProjectError>),
}

impl Told for LayoutError {
    fn text(&self) -> Text {
        match self {
            Self::Port(error) => error.text(),
            Self::Schema(detail) => text!("project-schema", detail),
            Self::Invalid(error) => text!("project-layout-invalid", count = error.len()),
        }
    }
}

displayed!(LayoutError);
