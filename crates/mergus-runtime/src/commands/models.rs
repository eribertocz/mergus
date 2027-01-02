//! The project read whole, once per command.

use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_cycle::{CycleError, ProjectView, ReadPorts, Stop, read_project, warning_diagnostic};
use mergus_engine_polars::child_environment;
use mergus_ports::Python;
use mergus_project::ReadProject;
use mergus_publish::scratch_dir;

use crate::commands::error::CommandError;
use crate::commands::freshness::project_python;
use crate::commands::halt::Halt;
use crate::commands::ports::Ports;
use crate::commands::{project, python};

/// A project read whole by a command that only reads.
pub(crate) struct Whole {
    pub(crate) view: ProjectView,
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
/// Halts with every problem of the project, and when it cannot be found or read.
pub(crate) fn read(ports: &Ports<'_>, run_id: &str) -> Result<Whole, Halt> {
    let root = project::find(ports.environment, ports.files)?;
    let mut warnings = Vec::new();
    let python = project_python(ports, &root, run_id)
        .map_err(|warning| warnings.push(*warning))
        .ok()
        .flatten();
    match read_with(ports, &root, python.as_deref()) {
        Ok(view) => {
            warnings.extend(view.read.warnings.iter().map(warning_diagnostic));
            Ok(Whole { view, warnings })
        }
        Err(Halt::Refused(problems)) => Err([warnings, problems].concat().into()),
        Err(halt) => Err(halt),
    }
}

/// Stage 1 of the project at `root`, every error at once (MG-REQ-0702), its `.py` models with
/// `python`; without it, what they read is unknown. The project is seen from the environment of
/// `ports` (MG-REQ-1206.2).
///
/// # Errors
///
/// Halts with every problem of the project, and when it cannot be read.
pub(crate) fn read_with(
    ports: &Ports<'_>,
    root: &Path,
    python: Option<&dyn Python>,
) -> Result<ProjectView, Halt> {
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python,
        database: ports.database,
    };
    let read = read_project(&read_ports, root).map_err(Stop::from)?;
    let view = ProjectView::of(&ports.cycle(), read);
    // The environment was checked before the command started (MG-REQ-1206.3).
    Ok(view.map_err(CycleError::from)?)
}

/// A project read whole by a command that executes its steps.
pub(crate) struct Opened<T> {
    pub(crate) view: ProjectView,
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
/// Halts with every problem of the project, with what `ask` halts with, when the project cannot
/// be found or read, and when no Python can run its Polars steps.
pub(crate) fn open<T>(
    ports: &Ports<'_>,
    run_id: &str,
    ask: impl Fn(&ProjectView) -> Result<T, Halt>,
) -> Result<Opened<T>, Halt> {
    let root = project::find(ports.environment, ports.files)?;
    let mut view = read_with(ports, &root, None)?;
    let mut asked = ask(&view)?;
    let python = interpreter(ports, &view.read, run_id)?;
    if let Some(python) = &python {
        view = read_with(ports, &root, Some(python.as_ref()))?;
        // The models a `.py` model reads are known only now.
        asked = ask(&view)?;
    }
    Ok(Opened {
        view,
        python,
        asked,
    })
}

/// The Python of the Polars steps, opened once for the run `run_id` of `read` when it
/// has a `.py` model: the configured one, or the managed environment, created now when it is
/// missing (MG-REQ-0681.1). Its children get only the allowlisted environment, with the run's
/// scratch directory as their temporary directory (MG-REQ-0636.1).
///
/// # Errors
///
/// Fails with [`CommandError::Python`] when no Python can run the steps, or when Ctrl-C ended the
/// creation of the environment, which ends the run as cancelled (MG-REQ-0710.2).
fn interpreter(
    ports: &Ports<'_>,
    read: &ReadProject,
    run_id: &str,
) -> Result<Option<Box<dyn Python>>, CommandError> {
    let is_python = |path: &str| path.ends_with(".py");
    if !read
        .models
        .iter()
        .any(|model| is_python(&model.options.path))
    {
        return Ok(None);
    }
    let work = project::work_of(ports.environment, ports.files, &read.root)?;
    let scratch = scratch_dir(&work, run_id);
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    python::ready(ports, &read.root, env).map(Some)
}
