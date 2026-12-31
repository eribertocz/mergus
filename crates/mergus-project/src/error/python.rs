//! The problems of a `.py` model (MG-REQ-0612 to MG-REQ-0616, MG-REQ-0687).

use mergus_contracts::{Text, Told, displayed, text};

/// A problem of a `.py` model. Paths are relative to the project root, separated by `/`;
/// lines and columns start at 1, a column counting characters.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PythonModelError {
    /// A public top-level function is an `async def` (MG-REQ-0612.1).
    AsyncStep {
        /// The path of the model.
        path: String,
        /// The name of the function.
        step: String,
        /// The line of its `def`.
        line: usize,
    },
    /// A step returns SQL as a string literal (MG-REQ-0687.1).
    SqlStep {
        /// The path of the model.
        path: String,
        /// The name of the step.
        step: String,
        /// The line of its first `return`.
        line: usize,
    },
    /// A model or `lib` module imports something that is not `polars`, the standard library
    /// or a `lib` module (MG-REQ-0687.2).
    ForeignImport {
        /// The path of the file.
        path: String,
        /// The line of the import.
        line: usize,
        /// The column of the import.
        column: usize,
        /// The module, as written.
        module: String,
        /// The module of `lib/` the statement means, which it can import by name.
        instead: Option<String>,
    },
    /// A step returns no Polars expression, has no `return`, or mixes SQL and Polars
    /// (MG-REQ-0613.2).
    InvalidReturn {
        /// The path of the model.
        path: String,
        /// The name of the step.
        step: String,
        /// The line of the `return`, or of the `def` of a step with no `return`.
        line: usize,
        /// What the step returns, and what it should return instead.
        problem: Text,
    },
    /// A parameter names no parameter of the project, step of the file, model, raw table or seed (MG-REQ-0614.1).
    UnresolvedParameter {
        /// The path of the model.
        path: String,
        /// The name of the step.
        step: String,
        /// The name of the parameter.
        parameter: String,
        /// The line of the parameter.
        line: usize,
        /// The column of the parameter.
        column: usize,
        /// The closest known name, within 3 edits (MG-REQ-0614.1).
        suggestion: Option<String>,
    },
    /// A parameter is `*args` or `**kwargs` (MG-REQ-0614.2).
    VariadicParameter {
        /// The path of the model.
        path: String,
        /// The name of the step.
        step: String,
        /// The parameter as written, with its `*` or `**`.
        parameter: String,
        /// The line of the parameter.
        line: usize,
        /// The column of the parameter.
        column: usize,
    },
    /// A parameter is positional-only, before `/`: inputs are passed by keyword
    /// (MG-REQ-0614.2).
    PositionalOnlyParameter {
        /// The path of the model.
        path: String,
        /// The name of the step.
        step: String,
        /// The name of the parameter.
        parameter: String,
        /// The line of the parameter.
        line: usize,
        /// The column of the parameter.
        column: usize,
    },
    /// The steps of one file read each other in a cycle (MG-REQ-0614.2).
    StepCycle {
        /// The path of the model.
        path: String,
        /// The steps of the cycle, each reading the next, from the first in the file.
        steps: Vec<String>,
        /// The line of the `def` of the first step.
        line: usize,
    },
    /// No step is named like the file (MG-REQ-0615).
    MissingResult {
        /// The path of the model.
        path: String,
        /// The file stem, the name the function must have.
        stem: String,
    },
    /// A model or `lib` file is not valid Python (MG-REQ-0611.1).
    PythonSyntax {
        /// The path of the file.
        path: String,
        /// The line of the error, when Python gives one.
        line: Option<usize>,
        /// The column of the error, when Python gives one.
        column: Option<usize>,
        /// Python's message.
        message: String,
    },
    /// A model file makes data eager (MG-REQ-0616).
    EagerCall {
        /// The path of the model.
        path: String,
        /// The line of the call.
        line: usize,
        /// The column of the call.
        column: usize,
        /// The call as found, such as `.collect()` or `pl.DataFrame()`.
        call: String,
    },
}

impl PythonModelError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::AsyncStep { .. } => "MG-0618",
            Self::InvalidReturn { .. } => "MG-0619",
            Self::UnresolvedParameter { .. } => "MG-0620",
            Self::VariadicParameter { .. } => "MG-0621",
            Self::StepCycle { .. } => "MG-0622",
            Self::MissingResult { .. } => "MG-0623",
            Self::EagerCall { .. } => "MG-0624",
            Self::PositionalOnlyParameter { .. } => "MG-0625",
            Self::PythonSyntax { .. } => "MG-0626",
            Self::SqlStep { .. } => "MG-0644",
            Self::ForeignImport { .. } => "MG-0645",
        }
    }

    /// Returns the path of the model.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::AsyncStep { path, .. }
            | Self::InvalidReturn { path, .. }
            | Self::UnresolvedParameter { path, .. }
            | Self::VariadicParameter { path, .. }
            | Self::StepCycle { path, .. }
            | Self::MissingResult { path, .. }
            | Self::PositionalOnlyParameter { path, .. }
            | Self::PythonSyntax { path, .. }
            | Self::SqlStep { path, .. }
            | Self::ForeignImport { path, .. }
            | Self::EagerCall { path, .. } => path,
        }
    }

    /// Returns the line that caused the error, when there is one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::AsyncStep { line, .. }
            | Self::InvalidReturn { line, .. }
            | Self::UnresolvedParameter { line, .. }
            | Self::VariadicParameter { line, .. }
            | Self::StepCycle { line, .. }
            | Self::PositionalOnlyParameter { line, .. }
            | Self::SqlStep { line, .. }
            | Self::ForeignImport { line, .. }
            | Self::EagerCall { line, .. } => Some(*line),
            Self::PythonSyntax { line, .. } => *line,
            Self::MissingResult { .. } => None,
        }
    }

    /// Returns the column that caused the error, when there is one.
    #[must_use]
    pub fn column(&self) -> Option<usize> {
        match self {
            Self::UnresolvedParameter { column, .. }
            | Self::VariadicParameter { column, .. }
            | Self::PositionalOnlyParameter { column, .. }
            | Self::ForeignImport { column, .. }
            | Self::EagerCall { column, .. } => Some(*column),
            Self::PythonSyntax { column, .. } => *column,
            _ => None,
        }
    }
}

impl Told for PythonModelError {
    // size: one table: the message of each error
    fn text(&self) -> Text {
        match self {
            Self::AsyncStep { path, step, line } => text!("project-async-step", path, line, step),
            Self::SqlStep { path, step, line } => text!("project-sql-step", path, line, step),
            Self::ForeignImport {
                path,
                line,
                column,
                module,
                instead,
            } => text!(
                "project-foreign-import",
                path,
                line,
                column,
                module,
                fix = import_fix(instead.as_deref())
            ),
            Self::InvalidReturn {
                path,
                step,
                line,
                problem,
            } => text!("project-invalid-return", path, line, step, problem),
            Self::UnresolvedParameter {
                path,
                step,
                parameter,
                line,
                column,
                suggestion,
            } => text!(
                "project-unresolved-parameter",
                path,
                line,
                column,
                parameter,
                step
            )
            .suggesting(suggestion.as_deref()),
            Self::VariadicParameter {
                path,
                step,
                parameter,
                line,
                column,
            } => text!(
                "project-variadic-parameter",
                path,
                line,
                column,
                parameter,
                step
            ),
            Self::PositionalOnlyParameter {
                path,
                step,
                parameter,
                line,
                column,
            } => text!(
                "project-positional-only-parameter",
                path,
                line,
                column,
                parameter,
                step
            ),
            Self::StepCycle { path, steps, line } => {
                text!("project-step-cycle", path, line, steps = cycle_names(steps))
            }
            Self::MissingResult { path, stem } => text!("project-missing-result", path, stem),
            Self::PythonSyntax {
                path,
                line,
                column,
                message,
            } => text!(
                "project-python-syntax",
                path,
                located = match (line, column) {
                    (Some(_), Some(_)) => "column",
                    (Some(_), None) => "line",
                    _ => "no",
                },
                line = line.unwrap_or_default(),
                column = column.unwrap_or_default(),
                message
            ),
            Self::EagerCall {
                path,
                line,
                column,
                call,
            } => text!("project-eager-call", path, line, column, call),
        }
    }
}

displayed!(PythonModelError);

/// What to write in place of an import that is not allowed: `instead`, a module of `lib/`, when
/// the statement means one.
fn import_fix(instead: Option<&str>) -> Text {
    match instead {
        Some(module) => text!("project-import-instead", module),
        None => text!("project-import-only"),
    }
}

/// The steps of a cycle, back to the first.
fn cycle_names(steps: &[String]) -> String {
    let names = steps.iter().chain(steps.first());
    let names: Vec<String> = names.map(|name| format!("`{name}`")).collect();
    names.join(" -> ")
}
