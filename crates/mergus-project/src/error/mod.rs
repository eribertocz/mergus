//! The errors of reading a project.

// size: every problem of a configuration file is a variant of one enum

use mergus_contracts::{Text, Told, Value, displayed, text};
use std::fmt;

use mergus_ports::PortError;

mod access;
mod edit;
mod parameters;
mod python;
mod steps;
mod warning;

pub use edit::{StepEditError, StepEditRefusal};
pub use parameters::ParameterError;
pub use python::PythonModelError;
pub use steps::StepError;
pub use warning::ProjectWarning;
mod format;

use format::{cycle_names, cycle_references};

/// The kind of a name checked by MG-REQ-0305.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameKind {
    /// A model: the stem of a `.sql` or `.py` file under `models/`.
    Model,
    /// A folder: a directory under `models/`, other than a schema.
    Folder,
    /// A schema: a directory directly under `code/models/gold/`.
    Schema,
    /// A source: the stem of a `code/sources/*.toml` file.
    Source,
    /// A seed: the stem of a `code/seeds/*.csv` file.
    Seed,
}

impl fmt::Display for NameKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Model => "model",
            Self::Folder => "folder",
            Self::Schema => "schema",
            Self::Source => "source",
            Self::Seed => "seed",
        })
    }
}

/// A problem of the project. Paths are relative to the project root, separated by `/`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProjectError {
    /// Two model files have the same stem (MG-REQ-0303).
    DuplicateModel {
        /// The model name.
        name: String,
        /// The path of the first file, in walking order.
        first: String,
        /// The path of the later file.
        second: String,
    },
    /// A model has a `.sql` and a `.py` file (MG-REQ-0677.4).
    TwoLanguages {
        /// The model name.
        name: String,
        /// The path of the first file, in walking order.
        first: String,
        /// The path of the later file.
        second: String,
    },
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
    /// The value of `partition_by` is not a period of a column (MG-REQ-0658.1).
    InvalidPartition {
        /// The path of the file.
        path: String,
        /// The line of the value, from 1.
        line: usize,
        /// The key, dotted from the root of the file.
        key: String,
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
    /// A section of a folder `mergus.toml` names no model file of its folder (MG-REQ-0331).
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
    /// A `.sql` model reads a table the project does not know (MG-REQ-0307, MG-REQ-0373).
    UnknownReference {
        /// The path of the model.
        path: String,
        /// The line of the reference, from 1.
        line: usize,
        /// The column of the reference, from 1, in Unicode scalar values.
        column: usize,
        /// The reference as written, its parts joined by `.`.
        name: String,
        /// The closest known table (MG-REQ-0359).
        suggestion: Option<String>,
    },
    /// A `.sql` model is not one read-only `SELECT` (MG-REQ-0308, MG-REQ-0374).
    ForbiddenSql {
        /// The path of the model.
        path: String,
        /// The line of the construct, from 1.
        line: usize,
        /// The column of the construct, from 1, in Unicode scalar values.
        column: usize,
        /// The rejected construct.
        construct: Text,
    },
    /// The references of `.sql` models form a cycle (MG-REQ-0375).
    ModelCycle {
        /// Every model of the cycle in reference order, from the first in name order.
        models: Vec<String>,
        /// For each model of `models`, the path of its file and the line, from 1, of its
        /// reference to the next model of the cycle.
        references: Vec<(String, usize)>,
    },
    /// DuckDB refuses to bind a `.sql` model against its inputs (MG-REQ-0604).
    UnpreparableSql {
        /// The path of the model.
        path: String,
        /// What DuckDB reports.
        message: Text,
    },
    /// A `.sql` model has a positional parameter (MG-REQ-0603).
    PositionalParameter {
        /// The path of the model.
        path: String,
        /// The line of the parameter, from 1.
        line: usize,
        /// The column of the parameter, from 1.
        column: usize,
        /// The parameter as written, such as `?` or `$1`.
        written: String,
    },
    /// A macro file holds a statement DuckDB refuses, or creates an object other than a
    /// macro (MG-REQ-0641.2).
    ForbiddenMacroFile {
        /// The path of the macro file.
        path: String,
        /// DuckDB's refusal, or the objects the file creates.
        reason: Text,
    },
    /// Two macros have one name, compared without case (MG-REQ-0642).
    DuplicateMacro {
        /// The name of the later macro.
        name: String,
        /// The path of the earlier file, in the sorted order of `macros/`.
        first: String,
        /// The path of the later file.
        path: String,
    },
    /// A macro has the name of a DuckDB built-in function or of a macro of Mergus, such as
    /// `as_of`, compared without case (MG-REQ-0642).
    MacroShadowsBuiltin {
        /// The name of the macro.
        name: String,
        /// The path of its file.
        path: String,
        /// The name of the built-in, as DuckDB or Mergus gives it.
        builtin: String,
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
    /// A problem of a parameter (MG-REQ-0693 to MG-REQ-0695).
    Parameter(#[from] Box<ParameterError>),
    /// A problem of the steps of a model (MG-REQ-0671, MG-REQ-0672, MG-REQ-0676).
    Step(#[from] StepError),
    /// A step operation that cannot be done (MG-REQ-0377.8).
    StepEdit(#[from] StepEditError),
    /// A problem of a `.py` model (MG-REQ-0612 to MG-REQ-0616).
    Python(#[from] PythonModelError),
}

impl Told for ProjectError {
    // size: one table: the message of each error
    fn text(&self) -> Text {
        match self {
            Self::DuplicateModel {
                name,
                first,
                second,
            } => text!("project-duplicate-model", name, first, second),
            Self::TwoLanguages {
                name,
                first,
                second,
            } => text!("project-two-languages", name, first, second),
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
                suggestion,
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
            Self::InvalidPartition { path, line, key } => {
                text!("project-invalid-partition", path, line, key)
            }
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
            Self::UnknownReference {
                path,
                line,
                column,
                name,
                suggestion,
            } => text!("project-unknown-reference", path, line, column, name)
                .suggesting(suggestion.as_deref()),
            Self::ForbiddenSql {
                path,
                line,
                column,
                construct,
            } => text!("project-forbidden-sql", path, line, column, construct),
            Self::ModelCycle { models, references } => text!(
                "project-model-cycle",
                models = cycle_names(models),
                references = Value::Listed(cycle_references(models, references), "; ")
            ),
            Self::UnpreparableSql { path, message } => {
                text!("project-unpreparable-sql", path, message)
            }
            Self::PositionalParameter {
                path,
                line,
                column,
                written,
            } => text!("project-positional-parameter", path, line, column, written),
            Self::ForbiddenMacroFile { path, reason } => {
                text!("project-forbidden-macro-file", path, reason)
            }
            Self::DuplicateMacro { name, first, path } => {
                text!("project-duplicate-macro", name, first, path)
            }
            Self::MacroShadowsBuiltin {
                name,
                path,
                builtin,
            } => text!("project-macro-shadows-builtin", path, name, builtin),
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
            Self::Parameter(error) => error.text(),
            Self::Step(error) => error.text(),
            Self::StepEdit(error) => error.text(),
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
