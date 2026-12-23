//! The project read whole, once per command, and its models as the commands need them: their
//! options, their identifier, their code and the tables they read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_plan::{PlanModel, PlanRequest};
use mergus_ports::Python;
use mergus_project::{Configuration, Effective, Identifier, LayoutError, ModelOptions};
use mergus_runtime::{
    ReadError, ReadModel, ReadPorts, ReadProject, add_uses, read_project, with_macros,
};

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::execution::interpreter;
use crate::freshness::project_python;
use crate::project;
use crate::run::Ports;

/// One model of the project.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProjectModel {
    /// Its effective options, with their origins (MG-REQ-0335).
    pub(crate) options: ModelOptions,
    /// Its stable identifier (MG-REQ-0368).
    pub(crate) identifier: Identifier,
    /// The text of its file.
    pub(crate) code: String,
    /// The code its fingerprint and definition hash take: the
    /// [`mergus_runtime::model_code`] of its file (MG-REQ-1204.1, MG-REQ-1204.2).
    pub(crate) definition_code: String,
    /// The texts of its tests its fingerprint and definition hash take (MG-REQ-0806.8).
    pub(crate) tests: Vec<String>,
    /// The tables it reads, resolved (MG-REQ-0373): a model bare, a raw table as
    /// `raw.<table>`.
    pub(crate) inputs: Vec<String>,
    /// The parameters it reads, of the project and of the run, sorted.
    pub(crate) parameters: Vec<String>,
    /// `macro:<name>` to the hash of each macro it uses (MG-REQ-0644.2).
    pub(crate) macros: BTreeMap<String, String>,
    /// Whether it is published in gold (MG-REQ-0103).
    pub(crate) published: bool,
}

impl ProjectModel {
    /// The model name.
    pub(crate) fn name(&self) -> &str {
        &self.options.name
    }

    /// The path of its file, relative to the project root, separated by `/`.
    pub(crate) fn path(&self) -> &str {
        &self.options.path
    }

    /// Its tags: the items of its effective `tags` option.
    pub(crate) fn tags(&self) -> BTreeSet<String> {
        match self.options.options.get("tags") {
            Some(Effective::List(items)) => items
                .iter()
                .filter_map(|item| item.value.as_str().map(str::to_owned))
                .collect(),
            _ => BTreeSet::new(),
        }
    }
}

/// The project as the commands need it, from a [`ReadProject`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Project {
    /// The root of the project.
    pub(crate) root: PathBuf,
    /// The names of its sources, sorted.
    pub(crate) sources: Vec<String>,
    /// Its models, in the walking order of the layout.
    pub(crate) models: Vec<ProjectModel>,
}

impl Project {
    /// The model named `name`.
    pub(crate) fn model(&self, name: &str) -> Option<&ProjectModel> {
        self.models.iter().find(|model| model.name() == name)
    }

    /// The project of `read`, one reading for every command: its plan, its selections and what
    /// they show follow its `.py` models as its `.sql` ones.
    pub(crate) fn of(read: &ReadProject) -> Self {
        let gold: BTreeSet<&str> = read
            .layout
            .models
            .iter()
            .filter(|model| model.published_name().is_some())
            .map(|model| model.name.as_str())
            .collect();
        let model = |model: &ReadModel| ProjectModel {
            options: model.options.clone(),
            identifier: model.identifier.clone(),
            code: model.code.clone(),
            definition_code: model.definition_code.clone(),
            tests: model.tests.clone(),
            inputs: model.inputs.clone(),
            parameters: model.parameters.clone(),
            macros: model.macros.clone(),
            published: gold.contains(model.options.name.as_str()),
        };
        Self {
            root: read.root.clone(),
            sources: source_names(&read.configuration),
            models: read.models.iter().map(model).collect(),
        }
    }

    /// The models as `mergus-plan` plans them.
    pub(crate) fn planned_models(&self) -> Vec<PlanModel> {
        let planned = |model: &ProjectModel| {
            let inputs = with_macros(&model.inputs, &model.macros);
            let code = &model.definition_code;
            PlanModel::from_project(&model.options, &model.identifier, code, &inputs)
                .with_tests(&model.tests)
        };
        self.models.iter().map(planned).collect()
    }

    /// Gives `request` the hashes of the macros and the values in `configuration` of the
    /// parameters each model uses (MG-REQ-0644.2, MG-REQ-0696).
    pub(crate) fn add_uses(&self, request: &mut PlanRequest, configuration: &Configuration) {
        for model in &self.models {
            let reads = (model.parameters.as_slice(), &configuration.parameters);
            add_uses(request, model.name(), &model.macros, reads);
        }
    }

    /// The names of the models that read the model `name`, sorted.
    pub(crate) fn readers(&self, name: &str) -> Vec<&str> {
        let mut readers: Vec<&str> = self
            .models
            .iter()
            .filter(|model| model.inputs.iter().any(|input| input == name))
            .map(ProjectModel::name)
            .collect();
        readers.sort_unstable();
        readers
    }
}

/// A project read whole.
pub(crate) struct Whole {
    pub(crate) project: Project,
    /// What it was made from, with the configuration of every environment.
    pub(crate) read: ReadProject,
    /// The warnings of the reading.
    pub(crate) warnings: Vec<Diagnostic>,
}

/// Reads the project found from the current directory whole, its `.py` models with the
/// project's Python, for the command `run_id`, which only reads: it creates no environment
/// (MG-REQ-0681.1). Without a Python that can be used, the warning `MG-0719` comes first and
/// what the `.py` models read is unknown. The Python functions its models apply to rows are
/// warnings too (MG-REQ-0689).
///
/// # Errors
///
/// Returns every problem of the project as `Ok(Err(..))`; fails when it cannot be found or
/// read.
pub(crate) fn read(
    ports: &Ports<'_>,
    run_id: &str,
) -> Result<Result<Whole, Vec<Diagnostic>>, CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut warnings = Vec::new();
    let python = project_python(ports, &root, run_id)
        .map_err(|warning| warnings.push(*warning))
        .ok()
        .flatten();
    match read_with(ports, &root, python.as_deref())? {
        Ok(read) => {
            warnings.extend(read.warnings.iter().map(Diagnostic::of_warning));
            Ok(Ok(Whole {
                project: Project::of(&read),
                read,
                warnings,
            }))
        }
        Err(problems) => {
            warnings.extend(problems);
            Ok(Err(warnings))
        }
    }
}

/// Stage 1 of the project at `root`, every error at once (MG-REQ-0702), its `.py` models with
/// `python`; without it, what they read is unknown.
///
/// # Errors
///
/// Returns every problem of the project as `Ok(Err(..))`; fails when it cannot be read.
pub(crate) fn read_with(
    ports: &Ports<'_>,
    root: &Path,
    python: Option<&dyn Python>,
) -> Result<Result<ReadProject, Vec<Diagnostic>>, CliError> {
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python,
        database: ports.database,
    };
    match read_project(&read_ports, root) {
        Ok(read) => Ok(Ok(read)),
        Err(ReadError::Invalid(files)) => {
            let errors = files.iter().flat_map(|file| &file.errors);
            Ok(Err(errors.map(Diagnostic::of_project).collect()))
        }
        Err(ReadError::Unreadable(error @ LayoutError::Schema(_))) => {
            Err(CliError::Internal(error.to_string()))
        }
        Err(ReadError::Unreadable(error)) => Err(CliError::Unreadable(error.to_string())),
    }
}

/// A project read whole by a command that executes its steps.
pub(crate) struct Opened<T> {
    pub(crate) project: Project,
    pub(crate) read: ReadProject,
    /// The Python of its Polars steps, `None` without a `.py` model.
    pub(crate) python: Option<Box<dyn Python>>,
    /// What the command asked of the project.
    pub(crate) asked: T,
}

/// Reads the project found from the current directory whole, for the command `run_id`, which
/// plans or executes its steps, and what it asks of it with `ask`, such as its selection. A project with
/// a `.py` model is read first without Python, so that what is wrong already, in it or in what
/// is asked, stops the command before an environment is created (MG-REQ-0681.1); a project
/// without one starts no Python.
///
/// # Errors
///
/// Returns every problem of the project, or of what is asked, as `Ok(Err(..))`; fails when it
/// cannot be found or read, when `ask` fails, and when no Python can run its Polars steps.
pub(crate) fn open<T, E: From<CliError>>(
    ports: &Ports<'_>,
    run_id: &str,
    ask: impl Fn(&Project, &ReadProject) -> Result<Result<T, Vec<Diagnostic>>, E>,
) -> Result<Result<Opened<T>, Vec<Diagnostic>>, E> {
    let root = project::find(ports.environment, ports.files)?;
    let mut read = match read_with(ports, &root, None)? {
        Ok(read) => read,
        Err(problems) => return Ok(Err(problems)),
    };
    let mut project = Project::of(&read);
    let mut asked = match ask(&project, &read)? {
        Ok(asked) => asked,
        Err(problems) => return Ok(Err(problems)),
    };
    let python = interpreter(ports, &project, run_id)?;
    if let Some(python) = &python {
        read = match read_with(ports, &root, Some(python.as_ref()))? {
            Ok(read) => read,
            Err(problems) => return Ok(Err(problems)),
        };
        project = Project::of(&read);
        // The models a `.py` model reads are known only now.
        asked = match ask(&project, &read)? {
            Ok(asked) => asked,
            Err(problems) => return Ok(Err(problems)),
        };
    }
    Ok(Ok(Opened {
        project,
        read,
        python,
        asked,
    }))
}

/// The names of the sources of `configuration`, sorted.
fn source_names(configuration: &Configuration) -> Vec<String> {
    let mut names: Vec<String> = configuration
        .sources
        .iter()
        .map(|source| source.name.clone())
        .collect();
    names.sort();
    names
}
