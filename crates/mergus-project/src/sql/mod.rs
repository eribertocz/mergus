//! The checks of `.sql` models on DuckDB's tree (MG-REQ-0193): every table they read is
//! known to the project (MG-REQ-0307, MG-REQ-0373), and they are one read-only `SELECT`
//! (MG-REQ-0308, MG-REQ-0374), and their steps have valid names and read one another in order
//! (MG-REQ-0671, MG-REQ-0672, MG-REQ-0676).

mod capture;
mod chain;
mod chained;
mod cycle;
mod edit;
mod known;
pub(crate) mod lex;
mod name;
mod parameter;
mod partition_by;
mod refs;
mod resolve;
mod step;
mod steps;
mod tree;
mod write;

use mergus_contracts::{Text, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_ports::{FileSystem, PortError, SqlParser, message};
use serde_json::Value;

use steps::Unread;

pub use edit::{StepEdit, StepPlace, canonical_sql, edit_sql_steps, read_sql_steps};
pub use known::KnownTables;
pub(crate) use known::ParameterPlace;
pub use partition_by::{DeprecatedPartition, PARTITION_BY, PartitionBy, deprecated_partitions};
pub use step::{RunParameters, SchemaSession, SqlStep, read_sql_step, sql_schema};
pub use steps::{StepHeader, WrittenStep};

use crate::{
    InputSource, Layout, LayoutError, ModelLanguage, ProjectError, PythonModel, StepError,
};

/// What the steps of a model name, resolved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelReads {
    /// The tables it reads (MG-REQ-0373): lowercase, a model bare and a raw table or a seed as
    /// `raw.<table>`, sorted, each once. CTEs and its own steps are not tables.
    pub tables: Vec<String>,
    /// The parameters it reads, of the project and of the run, sorted, each once.
    pub parameters: Vec<String>,
    /// The functions its query calls, lowercase, whose macros enter its fingerprint
    /// (MG-REQ-0644.1); none for a `.py` model.
    pub calls: BTreeSet<String>,
}

/// Checks every `.sql` model of `layout`, parsed by `parser`, against what `known` says its
/// steps may name.
///
/// # Errors
///
/// Fails with [`LayoutError::Port`] when a model cannot be read or the parser cannot be
/// reached, and with [`LayoutError::Invalid`] carrying every problem found: the models in the
/// order of `layout`, the problems of each model ordered by line and column.
pub fn check_sql_models(
    files: &dyn FileSystem,
    root: &Path,
    layout: &Layout,
    known: &KnownTables,
    parser: &dyn SqlParser,
) -> Result<(), LayoutError> {
    let mut problems = Vec::new();
    for model in &layout.models {
        if model.language == ModelLanguage::Sql {
            let bytes = files.read(&root.join(&model.path))?;
            problems.extend(check_sql(&model.path, &bytes, known, parser)?);
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(LayoutError::Invalid(problems))
    }
}

/// Returns the problems of the `.sql` model at `path` holding `bytes`, ordered by line, then
/// column, then code.
///
/// # Errors
///
/// Fails when the parser cannot be reached.
pub fn check_sql(
    path: &str,
    bytes: &[u8],
    known: &KnownTables,
    parser: &dyn SqlParser,
) -> Result<Vec<ProjectError>, LayoutError> {
    walk_sql(path, bytes, known, parser).map(|checked| checked.problems)
}

/// Returns what each model of `layout` names, by model name: every `.sql` one, parsed by
/// `parser` and checked against `known`, and every `.py` one of `python`, already read. Cycles
/// are found over both in one pass (MG-REQ-0375.1).
///
/// # Errors
///
/// Fails as [`check_sql_models`] does, with every problem of every `.sql` model when one has
/// any, followed by one [`ProjectError::ModelCycle`] for each group of models, `.sql` or
/// `.py`, that read one another in a cycle (MG-REQ-0375).
pub fn read_model_reads(
    files: &dyn FileSystem,
    root: &Path,
    layout: &Layout,
    known: &KnownTables,
    parser: &dyn SqlParser,
    python: &[PythonModel],
) -> Result<BTreeMap<String, ModelReads>, LayoutError> {
    let mut problems = Vec::new();
    let mut found = Vec::new();
    let mut reads = BTreeMap::new();
    for model in &layout.models {
        if model.language == ModelLanguage::Sql {
            let bytes = files.read(&root.join(&model.path))?;
            let checked = walk_sql(&model.path, &bytes, known, parser)?;
            problems.extend(checked.problems);
            let parameters: BTreeSet<String> = checked.parameters.into_iter().collect();
            let of_model = ModelReads {
                tables: checked.references.keys().cloned().collect(),
                parameters: parameters.into_iter().collect(),
                calls: checked.calls,
            };
            reads.insert(model.name.clone(), of_model);
            found.push((model, checked.references));
        }
    }
    problems.extend(cycle::cycles(&found, python));
    if !problems.is_empty() {
        return Err(LayoutError::Invalid(problems));
    }
    let python = python.iter();
    reads.extend(python.map(|model| (model.name.clone(), python_reads(model))));
    Ok(reads)
}

/// What the parameters of the steps of `model` name.
fn python_reads(model: &PythonModel) -> ModelReads {
    let (mut tables, mut parameters) = (BTreeSet::new(), BTreeSet::new());
    for input in model.steps.iter().flat_map(|step| &step.inputs) {
        match &input.source {
            InputSource::Step(_) => false,
            InputSource::Model(name) => tables.insert(name.clone()),
            InputSource::Raw(table) => tables.insert(format!("raw.{table}")),
            InputSource::Parameter(name) => parameters.insert(name.clone()),
        };
    }
    ModelReads {
        tables: tables.into_iter().collect(),
        parameters: parameters.into_iter().collect(),
        calls: BTreeSet::new(),
    }
}

/// Walks the `.sql` model at `path` holding `bytes`: its problems ordered by line, then
/// column, then code, and its resolved references.
fn walk_sql(
    path: &str,
    bytes: &[u8],
    known: &KnownTables,
    parser: &dyn SqlParser,
) -> Result<tree::Checked, LayoutError> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        let at = Position { line: 1, column: 1 };
        let problem = forbidden(path, at, text!("project-text-not-utf8"));
        return Ok(tree::Checked::refused(vec![problem]));
    };
    let located = steps::locate(text);
    if located == Err(Unread::Empty) {
        let problem = StepError::None {
            path: path.to_owned(),
        };
        return Ok(tree::Checked::refused(vec![problem.into()]));
    }
    let tree = parse(text, parser)?;
    let (steps, problems) = match &located {
        Ok(steps) => (Some(&**steps), chain::names(path, text, steps, known)),
        Err(why) => (None, chain::unread(path, text, *why).into_iter().collect()),
    };
    let repeated = problems
        .iter()
        .any(|problem| matches!(problem, StepError::Repeated { .. }));
    let problems = problems.into_iter().map(ProjectError::Step).collect();
    let mut checked = if repeated && is_error(&tree) {
        // DuckDB gives no tree for a name used twice, only a message without a place.
        tree::Checked::refused(problems)
    } else {
        let mut checked = tree::check(path, text, &tree, known, steps);
        checked.problems.extend::<Vec<_>>(problems);
        checked
    };
    checked.problems.sort_by(|left, right| {
        (left.line(), left.column(), left.code()).cmp(&(right.line(), right.column(), right.code()))
    });
    Ok(checked)
}

/// The tree of `text` that `parser` gives.
fn parse(text: &str, parser: &dyn SqlParser) -> Result<Value, LayoutError> {
    serde_json::from_str(&parser.parse(text)?).map_err(|error| {
        LayoutError::Port(PortError::Failed(message!(
            "project-ports-tree",
            error = error.to_string()
        )))
    })
}

/// Whether `tree` is the error of a text DuckDB does not parse.
fn is_error(tree: &Value) -> bool {
    tree.get("error").and_then(Value::as_bool) != Some(false)
}

/// A line and a column of a text, both from 1, the column counted in Unicode scalar values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Position {
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl Position {
    /// The position of the byte `offset` of `text`; the start of the text when `offset` is
    /// not in it.
    pub(crate) fn of(text: &str, offset: usize) -> Self {
        let Some(before) = text.get(..offset) else {
            return Self { line: 1, column: 1 };
        };
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        Self {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
        }
    }
}

/// The constructs of MG-REQ-0374 in `tree`, the tree of `text`, the body of a macro, which may
/// call the table macros of `known`. What it names is resolved where a model calls it.
pub(crate) fn forbidden_in(tree: &Value, text: &str, known: &KnownTables) -> Vec<Text> {
    let checked = tree::check("", text, tree, known, None);
    let problems = checked.problems.into_iter();
    problems
        .filter_map(|problem| match problem {
            ProjectError::ForbiddenSql { construct, .. } => Some(construct),
            _ => None,
        })
        .collect()
}

/// The error of MG-REQ-0374 for `construct`, at `at` of `path`.
pub(crate) fn forbidden(path: &str, at: Position, construct: Text) -> ProjectError {
    ProjectError::ForbiddenSql {
        path: path.to_owned(),
        line: at.line,
        column: at.column,
        construct,
    }
}
