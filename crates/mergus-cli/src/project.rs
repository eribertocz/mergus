//! Finding the project: the nearest directory, from the current one upwards, that holds
//! `project.toml` (MG-REQ-1344), or the directory of the file `--project-file` names
//! (MG-REQ-1354.2); and the cache directory `[cache]` sets (MG-REQ-1550.2).

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use mergus_ports::{Environment, FileSystem, Place, PortError, PortName};

use crate::args;
use crate::backup;
use crate::commands::{Command, PROJECT_FILE};
use crate::error::CliError;

/// The name of the file that makes a directory a project.
const PROJECT_TOML: &str = "project.toml";

/// Returns the root of the project the command works on.
///
/// # Errors
///
/// Fails with [`CliError::ProjectNotFound`] when no directory holds `project.toml`, and with
/// [`CliError::Unreadable`] when the current directory or a directory cannot be read.
pub(crate) fn find(
    environment: &dyn Environment,
    files: &dyn FileSystem,
) -> Result<PathBuf, CliError> {
    let start = environment
        .current_dir()
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    for directory in start.ancestors() {
        let found = files
            .exists(&directory.join(PROJECT_TOML))
            .map_err(|error| CliError::Unreadable(error.to_string()))?;
        if found {
            return Ok(directory.to_path_buf());
        }
    }
    Err(CliError::ProjectNotFound {
        start: start.display().to_string(),
    })
}

/// Returns the directory of the file `given` to `--project-file`, relative to the current
/// directory (MG-REQ-1354.2).
///
/// # Errors
///
/// Fails with [`CliError::NotAProjectFile`] when `given` is not an existing file named
/// `project.toml`, and with [`CliError::Unreadable`] when that cannot be known.
pub(crate) fn of_file(
    environment: &dyn Environment,
    files: &dyn FileSystem,
    given: &str,
) -> Result<PathBuf, CliError> {
    let unreadable = |error: PortError| CliError::Unreadable(error.to_string());
    let refused = || CliError::NotAProjectFile {
        given: given.to_owned(),
    };
    let path = if Path::new(given).is_absolute() {
        PathBuf::from(given)
    } else {
        environment.current_dir().map_err(unreadable)?.join(given)
    };
    if path.file_name() != Some(OsStr::new(PROJECT_TOML)) {
        return Err(refused());
    }
    // A directory of that name exists too, and only a directory can be listed.
    if !files.exists(&path).map_err(unreadable)? || files.list_dir(&path).is_ok() {
        return Err(refused());
    }
    path.parent().map(plain).ok_or_else(refused)
}

/// `path` without its `.` and `..` parts.
pub(crate) fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain
}

/// An environment whose current directory is the one of `--project-file`, so that every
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
            PortError::NotFound(Place::new(PortName::Environment, "find", PROJECT_TOML))
        })
    }

    fn var(&self, name: &str) -> Option<String> {
        self.inner.var(name)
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
}

/// The directory of the project of the command, whose relative locations and `[cache]` start
/// there, before the command runs; `None` when it has none, which the command itself reports.
pub(crate) fn of_command(environment: &dyn Environment, files: &dyn FileSystem) -> Option<PathBuf> {
    let invocation = args::parse(&environment.args()).ok()?;
    // MG-REQ-1551.7: a copy is read with the cache its own project sets.
    if invocation.command == Command::BackupVerify {
        return backup::project_of(environment, &invocation).ok();
    }
    match invocation.value(PROJECT_FILE) {
        Some(given) => of_file(environment, files, given).ok(),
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

/// Whether `path` names a text a project is written in, `.toml`, `.sql` or `.py`, outside its
/// `.mergus` directory: the files a command reads once (MG-REQ-1355.1).
pub(crate) fn is_project_file(path: &Path) -> bool {
    let extension = path.extension().and_then(OsStr::to_str);
    matches!(extension, Some("toml" | "sql" | "py")) && !path.iter().any(|part| part == ".mergus")
}
