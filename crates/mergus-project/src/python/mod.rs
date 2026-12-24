//! `.py` models read through the tree of the [`Python`] port, never imported (MG-REQ-0611):
//! public functions are steps (MG-REQ-0612), each returns a Polars LazyFrame (MG-REQ-0687.1),
//! parameter names wire the steps (MG-REQ-0614, MG-REQ-0695), the function named like the file is the
//! result (MG-REQ-0615), steps never make data eager (MG-REQ-0616), and the `lib` modules a
//! model imports are fingerprint inputs (MG-REQ-0618), the only other imports are `polars` and
//! the standard library (MG-REQ-0687.2), and Python functions applied to rows are warned of
//! (MG-REQ-0689).

use std::collections::{BTreeMap, BTreeSet};

use mergus_ports::{PortError, Python, PythonFunction, PythonTree};

use crate::{KnownTables, LayoutError, ProjectError, ProjectWarning, PythonModelError, StepError};

mod annotation;
mod eager;
mod imports;
mod lib_modules;
mod listing;
mod returns;
mod row_functions;
mod stdlib;
mod wiring;

pub use lib_modules::{PythonLib, PythonLibModule, read_python_lib};
pub use listing::read_python_steps;

/// A `.py` model whose steps passed the checks of MG-REQ-0612 to MG-REQ-0616
/// and MG-REQ-0687.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonModel {
    /// The path of the model, relative to the project root.
    pub path: String,
    /// The model name, the file stem: the name of the step that is its result (MG-REQ-0615).
    pub name: String,
    /// Its steps, in the order of the file (MG-REQ-0612.1).
    pub steps: Vec<PythonStep>,
    /// Its fingerprint inputs from `lib`: `lib:<module>` to `sha256:<hex>` of each module it
    /// imports, directly or through other `lib` modules (MG-REQ-0618.2).
    pub lib_inputs: BTreeMap<String, String>,
    /// The Python functions it and those `lib` modules apply to rows (MG-REQ-0689).
    pub warnings: Vec<ProjectWarning>,
}

impl PythonModel {
    /// Returns the step that is the model's result (MG-REQ-0615).
    #[must_use]
    pub fn result(&self) -> Option<&PythonStep> {
        self.steps.iter().find(|step| step.name == self.name)
    }
}

/// One step: a public top-level function (MG-REQ-0612).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonStep {
    /// Its name.
    pub name: String,
    /// The line of its `def`.
    pub line: usize,
    /// What each parameter reads, in the order of the parameters (MG-REQ-0614).
    pub inputs: Vec<StepInput>,
}

/// What a parameter of a step reads (MG-REQ-0614).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepInput {
    /// The parameter name.
    pub parameter: String,
    /// The line of the parameter (MG-REQ-0375.2).
    pub line: usize,
    /// What the name resolves to.
    pub source: InputSource,
}

/// What a parameter name resolves to (MG-REQ-0614).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputSource {
    /// Another step of the same file.
    Step(String),
    /// A model of the project.
    Model(String),
    /// A raw table of a source or a seed, named without its schema: `erp__sales`,
    /// `seed__countries`.
    Raw(String),
    /// A parameter of the project or of a run, resolved before every other name
    /// (MG-REQ-0695).
    Parameter(String),
}

/// Reads the `.py` model at `path` holding `bytes` through `python`, which parses it without
/// importing it (MG-REQ-0611). Its parameters resolve against its own steps and `known`;
/// `lib` gives the `lib` modules it may import, their fingerprints and their warnings.
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying the syntax error of a file that is not valid
/// Python, the [`StepError::None`] of one without a public function (MG-REQ-0671.4), or else
/// every [`PythonModelError`] and [`crate::ParameterError`] of the file: async steps, invalid
/// returns, parameters, cycles, the missing result, eager calls, then imports, each group in the
/// order of the file. An async step is reported once: neither its readers nor a missing result
/// repeat it.
/// Fails with [`LayoutError::Port`] when `python` fails otherwise.
pub fn read_python_model(
    path: &str,
    bytes: &[u8],
    known: &KnownTables,
    lib: &PythonLib,
    python: &dyn Python,
) -> Result<PythonModel, LayoutError> {
    let (name, tree) = (stem(path), parse(path, bytes, python)?);
    let (mut problems, rejected) = (Vec::new(), rejected(&tree));
    let functions = steps_of(path, &tree, &mut problems);
    if functions.is_empty() && rejected.is_empty() {
        return Err(no_step(path));
    }
    for function in &functions {
        returns::check(path, function, &tree, &mut problems);
    }
    let unwired = functions.iter().map(|function| PythonStep {
        name: function.name.clone(),
        line: to_usize(function.line),
        inputs: Vec::new(),
    });
    let mut steps: Vec<PythonStep> = unwired.collect();
    let names = wiring::Names {
        model: name,
        rejected: &rejected,
        known,
    };
    let mut problems: Vec<ProjectError> = problems.into_iter().map(Into::into).collect();
    wiring::wire(path, &names, &functions, &mut steps, &mut problems);
    if !steps.iter().any(|step| step.name == name) && !rejected.contains(name) {
        let (path, stem) = (path.to_owned(), name.to_owned());
        problems.push(PythonModelError::MissingResult { path, stem }.into());
    }
    let mut last = Vec::new();
    eager::check(path, &tree, &mut last);
    lib.check_imports(path, &tree.imports, &mut last);
    problems.extend(last.into_iter().map(ProjectError::Python));
    if !problems.is_empty() {
        return Err(LayoutError::Invalid(problems));
    }
    let lib_inputs = lib.fingerprint_inputs(&tree.imports);
    let own = row_functions::warnings(path, &tree);
    Ok(PythonModel {
        path: path.to_owned(),
        name: name.to_owned(),
        steps,
        warnings: own.into_iter().chain(lib.warnings(&lib_inputs)).collect(),
        lib_inputs,
    })
}

/// The error of the `.py` model at `path` without a public function (MG-REQ-0671.4).
fn no_step(path: &str) -> LayoutError {
    let path = path.to_owned();
    LayoutError::Invalid(vec![StepError::None { path }.into()])
}

/// The tree of the file at `path` holding `bytes`. A syntax error is a problem of the file
/// (MG-REQ-0611.1).
pub(super) fn parse(
    path: &str,
    bytes: &[u8],
    python: &dyn Python,
) -> Result<PythonTree, LayoutError> {
    match python.parse(&String::from_utf8_lossy(bytes)) {
        Ok(tree) => Ok(tree),
        Err(PortError::PythonSyntax {
            message,
            line,
            column,
        }) => Err(LayoutError::Invalid(vec![ProjectError::Python(
            PythonModelError::PythonSyntax {
                path: path.to_owned(),
                line: line.map(to_usize),
                column: column.map(to_usize),
                message,
            },
        )])),
        Err(error) => Err(error.into()),
    }
}

/// The steps of `tree`: its public top-level functions, in order. A public `async def` is a
/// problem and no step (MG-REQ-0612.1).
fn steps_of<'a>(
    path: &str,
    tree: &'a PythonTree,
    problems: &mut Vec<PythonModelError>,
) -> Vec<&'a PythonFunction> {
    let mut steps = Vec::new();
    for function in tree.functions.iter().filter(|f| !f.name.starts_with('_')) {
        if function.is_async {
            problems.push(PythonModelError::AsyncStep {
                path: path.to_owned(),
                step: function.name.clone(),
                line: to_usize(function.line),
            });
        } else {
            steps.push(function);
        }
    }
    steps
}

/// The public `async def` functions of `tree`: rejected steps (MG-REQ-0612.1).
fn rejected(tree: &PythonTree) -> BTreeSet<&str> {
    tree.functions
        .iter()
        .filter(|function| function.is_async && !function.name.starts_with('_'))
        .map(|function| function.name.as_str())
        .collect()
}

/// The stem of the file at `path`: its name without its last extension.
fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// A line or column of the tree as a `usize`.
fn to_usize(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
