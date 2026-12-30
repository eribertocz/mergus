//! Finding the project: the nearest directory, from the current one upwards, that holds
//! `project.toml` (MG-REQ-1344), or the one of the folder `--project` names
//! (MG-REQ-1354.2); and the cache directory `[cache]` sets (MG-REQ-1550.2).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use mergus_cycle::CycleError;
use mergus_ports::{Environment, FileSystem, Operation, Place, PortError, PortName};
use mergus_project::{CODE, plain, work_folder};

use crate::commands::args;
use crate::commands::backup;
use crate::commands::error::CommandError;
use crate::commands::table::{Command, PROJECT_FOLDER};

/// The name of the file that makes a directory a project.
const PROJECT_TOML: &str = "code/project.toml";

/// Returns the root of the project the command works on.
///
/// # Errors
///
/// Fails with [`CommandError::ProjectNotFound`] when no directory holds `project.toml`, and with
/// [`CommandError::Unreadable`] when the current directory or a directory cannot be read.
pub(crate) fn find(
    environment: &dyn Environment,
    files: &dyn FileSystem,
) -> Result<PathBuf, CommandError> {
    let start = environment
        .current_dir()
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    above(files, &start)?.ok_or_else(|| CommandError::ProjectNotFound {
        start: start.display().to_string(),
    })
}

/// Returns the folder `given` to `--project`, relative to the current directory: that of the
/// project, `code/` or any folder inside them (MG-REQ-0538.3).
///
/// # Errors
///
/// Fails with [`CommandError::NotAProject`] when no project is in `given` or in a folder above
/// it, and with [`CommandError::Unreadable`] when that cannot be known.
pub(crate) fn of_folder(
    environment: &dyn Environment,
    files: &dyn FileSystem,
    given: &str,
) -> Result<PathBuf, CommandError> {
    let unreadable = |error: PortError| CommandError::Unreadable(error.text());
    let start = environment.current_dir().map_err(unreadable)?;
    let found = above(files, &plain(&start.join(given)))?;
    found.ok_or_else(|| CommandError::NotAProject {
        given: given.to_owned(),
    })
}

/// The folder of the project that holds `start`: the nearest one with `code/project.toml`.
fn above(files: &dyn FileSystem, start: &Path) -> Result<Option<PathBuf>, CommandError> {
    for directory in start.ancestors() {
        let found = files
            .exists(&directory.join(PROJECT_TOML))
            .map_err(|error| CommandError::Unreadable(error.text()))?;
        if found {
            return Ok(Some(directory.to_path_buf()));
        }
    }
    Ok(None)
}

/// An environment whose current directory is the one of `--project`, so that every
/// command finds that project at once, without walking (MG-REQ-1354.2).
pub(crate) struct ProjectEnvironment<'a> {
    pub(crate) inner: &'a dyn Environment,
    /// The directory of the project, or `None` when the file given is not one: no other
    /// project is found in its place.
    pub(crate) root: Option<PathBuf>,
}

impl Environment for ProjectEnvironment<'_> {
    fn args(&self) -> Vec<String> {
        self.inner.args()
    }

    fn current_dir(&self) -> Result<PathBuf, PortError> {
        self.root.clone().ok_or_else(|| {
            PortError::NotFound(Place::new(
                PortName::Environment,
                Operation::Find,
                PROJECT_TOML,
            ))
        })
    }

    fn var(&self, name: &str) -> Option<String> {
        self.inner.var(name)
    }

    fn names(&self) -> Vec<String> {
        self.inner.names()
    }

    fn config_dir(&self) -> Option<PathBuf> {
        self.inner.config_dir()
    }

    fn cache_dir(&self) -> Option<PathBuf> {
        self.inner.cache_dir()
    }

    fn account(&self) -> Result<String, PortError> {
        self.inner.account()
    }

    fn host_name(&self) -> Option<String> {
        self.inner.host_name()
    }

    fn display_language(&self) -> Option<String> {
        self.inner.display_language()
    }
}

/// The directory of the project of the command, whose relative locations and `[cache]` start
/// there, before the command runs; `None` when it has none, which the command itself reports.
pub(crate) fn of_command(environment: &dyn Environment, files: &dyn FileSystem) -> Option<PathBuf> {
    let invocation = args::parse(&environment.args()).ok()?;
    // MG-REQ-1551.7: a copy is read with the cache its own project sets.
    if invocation.command == Command::BackupVerify {
        return backup::project_of(environment, &invocation).ok();
    }
    match invocation.value(PROJECT_FOLDER) {
        Some(given) => of_folder(environment, files, given).ok(),
        None => find(environment, files).ok(),
    }
}

/// The directory `[cache] location` of the project at `root` sets, relative to it, which
/// replaces `mergus/` under the user cache directory (MG-REQ-1550.2); `None` when it sets
/// none. A `project.toml` that cannot be read sets none: the command itself reports it.
pub(crate) fn cache_of(files: &dyn FileSystem, root: &Path) -> Option<PathBuf> {
    let text = String::from_utf8(files.read(&root.join(PROJECT_TOML)).ok()?).ok()?;
    let project = mergus_project::toml_to_json(PROJECT_TOML, &text).ok()?;
    let location = project.get("cache")?.get("location")?.as_str()?;
    (!location.is_empty()).then(|| root.join(location))
}

/// The work folder of the project at `root`, in the cache folder of the user of `environment`
/// (MG-REQ-0540.1).
///
/// # Errors
///
/// Fails with [`CycleError::NoDatabase`] when the user has no cache directory.
pub(crate) fn work_of(
    environment: &dyn Environment,
    files: &dyn FileSystem,
    root: &Path,
) -> Result<PathBuf, CommandError> {
    let cache = cache_folder(environment, files, root).ok_or(CycleError::NoDatabase)?;
    Ok(work_folder(&cache, root))
}

/// The cache folder of the project at `root`: the one it sets, or `mergus/` in the user cache
/// directory of `environment`; `None` without one.
pub(crate) fn cache_folder(
    environment: &dyn Environment,
    files: &dyn FileSystem,
    root: &Path,
) -> Option<PathBuf> {
    cache_of(files, root).or_else(|| Some(environment.cache_dir()?.join("mergus")))
}

/// Whether `path` names a text a project is written in, a `.toml`, `.sql`, `.py` or `.model.yaml` in
/// its `code/`: the files a command reads once (MG-REQ-1355.1).
pub(crate) fn is_project_file(path: &Path) -> bool {
    let extension = path.extension().and_then(OsStr::to_str);
    let name = path.file_name().and_then(OsStr::to_str);
    let is_declaration = name.is_some_and(|name| name.ends_with(".model.yaml"));
    (is_declaration || matches!(extension, Some("toml" | "sql" | "py")))
        && path.components().any(|part| part.as_os_str() == CODE)
}
