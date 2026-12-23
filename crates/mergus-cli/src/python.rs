//! The Python of the Polars steps: the managed environment of this version of Mergus, kept in
//! the cache and shared by every project (MG-REQ-0681), or the interpreter `project.toml`
//! sets (MG-REQ-0682); and `mergus python status`, `install` and `remove` (MG-REQ-0683).

// size: the managed environment and the three commands that show, create and delete it

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_contracts::generated::mergus_events_v1::{CommandResult, PythonEnvironment};
use mergus_engine_polars::child_environment;
use mergus_ports::{
    EntryKind, FileLock, FileSystem, PortError, Python, PythonInstallError, PythonVersions,
};
use mergus_project::{Layout, ModelLanguage, read_configuration, read_layout};

use crate::commands::Command;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::output::{Output, no_result};
use crate::project;
use crate::run::Ports;
use crate::validate::collect;

/// The version of Mergus, which names its environment.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The file written last in an environment: without it, its creation was interrupted.
const COMPLETE: &str = "complete";

/// The lock of the directory of the environments, so that two commands never create the same
/// one at once.
const LOCK: &str = ".lock";

/// How often a command that waits for [`LOCK`] tries again.
const LOCK_POLL: Duration = Duration::from_millis(200);

/// Why no Python can run the Polars steps.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PythonError {
    /// The managed environment could not be created (MG-REQ-0681.5).
    #[error(
        "the Python environment of the Polars steps could not be created in the cache directory \
         `{cache}`: {error}"
    )]
    NotCreated {
        /// The cache directory.
        cache: String,
        /// What failed, with the host or the file.
        error: PythonInstallError,
    },
    /// There is no directory to create the managed environment in.
    #[error(
        "the Python environment of the Polars steps could not be created: there is no user cache \
         directory; set `[cache] location` in `project.toml`"
    )]
    NoCache,
    /// A command that only reads found no managed environment it can use.
    #[error("the Python environment at `{0}` is not created yet; run `mergus python install`")]
    NotInstalled(String),
    /// The configured interpreter has another `polars` (MG-REQ-0682).
    #[error(
        "`[python] interpreter` `{interpreter}` has polars {found}, and Mergus {VERSION} needs \
         polars {recorded}; install polars {recorded} in it, or remove `[python] interpreter` to \
         use the environment Mergus manages"
    )]
    Mismatch {
        /// The interpreter.
        interpreter: String,
        /// The version of its `polars`.
        found: String,
        /// The version recorded in the binary.
        recorded: String,
    },
    /// The configured interpreter does not exist, cannot run or cannot import `polars`
    /// (MG-REQ-0617.4).
    #[error(
        "`[python] interpreter` `{interpreter}` cannot run the Polars steps ({detail}); set one \
         with polars {recorded}, or remove `[python] interpreter` to use the environment Mergus \
         manages"
    )]
    Unusable {
        /// The interpreter.
        interpreter: String,
        /// What it, or the system, said.
        detail: String,
        /// The version recorded in the binary.
        recorded: String,
    },
}

impl PythonError {
    /// The `MG-06xx` code of the error.
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::NotCreated { .. } | Self::NoCache | Self::NotInstalled(_) => "MG-0642",
            Self::Mismatch { .. } => "MG-0643",
            Self::Unusable { .. } => "MG-0629",
        }
    }
}

/// Where the managed environment of this version is.
struct Place {
    /// The directory `[cache] location` sets, else `mergus/` under the user cache directory
    /// (MG-REQ-1550.2).
    cache: PathBuf,
    /// The environment.
    directory: PathBuf,
}

impl Place {
    /// The place for the project at `root`, or for no project (MG-REQ-0683.5).
    fn of(ports: &Ports<'_>, root: Option<&Path>) -> Result<Self, PythonError> {
        let cache = root
            .and_then(|root| project::cache_of(ports.files, root))
            .or_else(|| Some(ports.environment.cache_dir()?.join("mergus")))
            .ok_or(PythonError::NoCache)?;
        let directory = cache.join("python").join(VERSION);
        Ok(Self { cache, directory })
    }

    /// The directory of the environments of every version.
    fn environments(&self) -> PathBuf {
        self.cache.join("python")
    }

    /// The directory of the downloaded `uv`.
    fn uv(&self) -> PathBuf {
        self.cache.join("uv")
    }

    fn failed(&self, error: PythonInstallError) -> PythonError {
        PythonError::NotCreated {
            cache: self.cache.display().to_string(),
            error,
        }
    }

    fn unwritable(&self, path: &Path, error: &PortError) -> PythonError {
        self.failed(PythonInstallError::Unwritable {
            path: path.to_path_buf(),
            detail: error.to_string(),
        })
    }
}

/// The environment variables of a child.
type Variables = Vec<(String, String)>;

/// The Python that runs the Polars steps of the project at `root`, whose children get the
/// environment `env`: the configured interpreter when its `polars` is the recorded one
/// (MG-REQ-0682), else the managed environment, created when it is missing, incomplete or
/// different (MG-REQ-0681.4).
///
/// # Errors
///
/// Fails with [`CliError::Python`] when neither can be used.
pub(crate) fn ready(
    ports: &Ports<'_>,
    root: &Path,
    env: Variables,
) -> Result<Box<dyn Python>, CliError> {
    if let Some(interpreter) = configured(ports, root, &env)? {
        return open(ports, &interpreter, env);
    }
    let place = Place::of(ports, Some(root))?;
    install(ports, &place, &env)?;
    open(ports, &ports.python.interpreter(&place.directory), env)
}

/// As [`ready`], but it creates nothing: for a command that only reads.
///
/// # Errors
///
/// Fails as [`ready`] does, and when the managed environment would have to be created.
pub(crate) fn existing(
    ports: &Ports<'_>,
    root: &Path,
    env: Variables,
) -> Result<Box<dyn Python>, CliError> {
    if let Some(interpreter) = configured(ports, root, &env)? {
        return open(ports, &interpreter, env);
    }
    let place = Place::of(ports, Some(root))?;
    if !is_right(ports, &place, &env) {
        let directory = place.directory.display().to_string();
        return Err(PythonError::NotInstalled(directory).into());
    }
    open(ports, &ports.python.interpreter(&place.directory), env)
}

/// The error of a port failure: with no code, a defect of Mergus (MG-REQ-0153.3).
pub(crate) fn failed(error: PortError) -> CliError {
    match error.code() {
        Some(_) => CliError::Port(error),
        None => CliError::Internal(error.to_string()),
    }
}

fn open(
    ports: &Ports<'_>,
    interpreter: &Path,
    env: Variables,
) -> Result<Box<dyn Python>, CliError> {
    ports.python.open(interpreter, env).map_err(failed)
}

/// The interpreter `project.toml` sets, once it is known to have the recorded `polars`
/// (MG-REQ-0682); `None` when it sets none.
fn configured(
    ports: &Ports<'_>,
    root: &Path,
    env: &[(String, String)],
) -> Result<Option<PathBuf>, CliError> {
    let configuration = read_configuration(ports.files, root)
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    let Some(given) = configuration.python_interpreter() else {
        return Ok(None);
    };
    let path = root.join(given);
    let recorded = ports.python.recorded().polars;
    let interpreter = given.to_owned();
    match ports.python.versions(&path, env) {
        Ok(found) if found.polars == recorded => Ok(Some(path)),
        Ok(found) => Err(PythonError::Mismatch {
            interpreter,
            found: found.polars,
            recorded,
        }
        .into()),
        Err(error) => Err(PythonError::Unusable {
            interpreter,
            detail: error.to_string(),
            recorded,
        }
        .into()),
    }
}

/// The versions the environment at `place` reports; `None` when it is missing or incomplete.
fn versions(ports: &Ports<'_>, place: &Place, env: &[(String, String)]) -> Option<PythonVersions> {
    let complete = place.directory.join(COMPLETE);
    if !ports.files.exists(&complete).unwrap_or(false) {
        return None;
    }
    let interpreter = ports.python.interpreter(&place.directory);
    ports.python.versions(&interpreter, env).ok()
}

/// Whether the environment at `place` is complete and has the recorded versions.
fn is_right(ports: &Ports<'_>, place: &Place, env: &[(String, String)]) -> bool {
    versions(ports, place, env).is_some_and(|found| found == ports.python.recorded())
}

/// Creates the environment at `place` unless it is right (MG-REQ-0681.4). A failure leaves
/// nothing that could be taken for an environment.
fn install(ports: &Ports<'_>, place: &Place, env: &[(String, String)]) -> Result<(), PythonError> {
    if is_right(ports, place, env) {
        return Ok(());
    }
    let environments = place.environments();
    ports
        .files
        .create_dir_all(&environments)
        .map_err(|error| place.unwritable(&environments, &error))?;
    let _lock = lock(ports, place)?;
    // Another command may have created it while this one waited.
    if is_right(ports, place, env) {
        return Ok(());
    }
    delete(ports.files, &place.directory)
        .map_err(|error| place.unwritable(&place.directory, &error))?;
    if let Err(error) = create(ports, place, env) {
        // The error to report is the first one; without its last file, what is left is not
        // used and the next command deletes it.
        delete(ports.files, &place.directory).ok();
        return Err(error);
    }
    remove_older(ports.files, &environments);
    Ok(())
}

/// Creates the environment at `place`, checks it and marks it as complete.
fn create(ports: &Ports<'_>, place: &Place, env: &[(String, String)]) -> Result<(), PythonError> {
    ports
        .python
        .install(&place.directory, &place.uv())
        .map_err(|error| place.failed(error))?;
    let interpreter = ports.python.interpreter(&place.directory);
    let failed = |detail: String| place.failed(PythonInstallError::Failed(detail));
    let found = ports
        .python
        .versions(&interpreter, env)
        .map_err(|error| failed(format!("the new environment does not work: {error}")))?;
    let recorded = ports.python.recorded();
    if found != recorded {
        return Err(failed(format!(
            "the new environment has Python {} with polars {}, not the recorded {} and {}",
            found.python, found.polars, recorded.python, recorded.polars
        )));
    }
    let complete = place.directory.join(COMPLETE);
    ports
        .files
        .write(&complete, b"")
        .map_err(|error| place.unwritable(&complete, &error))
}

/// Takes the lock of the environments, waiting for the command that holds it until Ctrl-C.
fn lock(ports: &Ports<'_>, place: &Place) -> Result<FileLock, PythonError> {
    let path = place.environments().join(LOCK);
    loop {
        match ports.files.lock(&path) {
            Ok(Some(lock)) => return Ok(lock),
            Ok(None) if ports.cancel.is_cancelled() => {
                let detail = "cancelled while another command used the environment".to_owned();
                return Err(place.failed(PythonInstallError::Failed(detail)));
            }
            Ok(None) => ports.clock.sleep(LOCK_POLL),
            Err(error) => return Err(place.unwritable(&path, &error)),
        }
    }
}

/// Removes the environments of older versions of Mergus from `environments`
/// (MG-REQ-0681.6). One that cannot be removed, such as one in use on Windows, waits for the
/// next creation: the new environment works without its removal.
fn remove_older(files: &dyn FileSystem, environments: &Path) {
    let Some(own) = release(VERSION) else {
        return;
    };
    for entry in files.list_dir(environments).unwrap_or_default() {
        let version = entry.file_name().and_then(|name| release(name.to_str()?));
        if version.is_some_and(|version| version < own) {
            delete(files, &entry).ok();
        }
    }
}

/// The three numbers of the version `text`; `None` when it is not one.
fn release(text: &str) -> Option<[u64; 3]> {
    let numbers: Vec<u64> = text
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    numbers.try_into().ok()
}

/// Deletes the directory `path`; one that does not exist is deleted already.
fn delete(files: &dyn FileSystem, path: &Path) -> Result<(), PortError> {
    match files.remove_dir_all(path) {
        Err(PortError::NotFound(_)) => Ok(()),
        done => done,
    }
}

/// The number of `.py` models of `layout`, each of which has a Polars step.
pub(crate) fn polars_models(layout: &Layout) -> usize {
    let python = |model: &&mergus_project::Model| model.language == ModelLanguage::Python;
    layout.models.iter().filter(python).count()
}

/// Runs `mergus python status`, `install` or `remove` (MG-REQ-0683), in a project or without
/// one (MG-REQ-0683.5).
///
/// # Errors
///
/// Returns the diagnostics of the layout when it is not valid; fails when the environment
/// cannot be created or removed.
pub(crate) fn command(
    ports: &Ports<'_>,
    command: Command,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let root = match project::find(ports.environment, ports.files) {
        Ok(root) => Some(root),
        Err(CliError::ProjectNotFound { .. }) => None,
        Err(error) => return Err(error),
    };
    let mut diagnostics = Vec::new();
    let mut models = 0;
    if let Some(root) = &root {
        let Some(layout) = collect(read_layout(ports.files, root), &mut diagnostics)? else {
            return Ok(diagnostics);
        };
        models = polars_models(&layout);
    }
    let place = Place::of(ports, root.as_deref())?;
    let env = child_environment(&place.cache.display().to_string(), ports.environment);
    let mut text = String::new();
    match command {
        Command::PythonInstall => install(ports, &place, &env)?,
        Command::PythonRemove => text = remove(ports, &place, models)?,
        _ => {}
    }
    let shown = show(ports, &place, &env, models);
    text.push_str(&described(&shown));
    output.set_result(CommandResult {
        python: Some(shown),
        ..no_result()
    });
    output.report(&text)?;
    Ok(diagnostics)
}

/// Deletes the environment at `place` and the downloaded `uv` (MG-REQ-0683.3), and returns
/// what that means for the `models` models of the project.
fn remove(ports: &Ports<'_>, place: &Place, models: usize) -> Result<String, CliError> {
    let found = [place.directory.clone(), place.uv()]
        .into_iter()
        .filter(|path| ports.files.exists(path).unwrap_or(true))
        .collect::<Vec<_>>();
    if !found.is_empty() {
        let environments = place.environments();
        let unwritable = |path: &Path, error: &PortError| CliError::Unwritable {
            path: path.display().to_string(),
            message: error.to_string(),
        };
        ports
            .files
            .create_dir_all(&environments)
            .map_err(|error| unwritable(&environments, &error))?;
        let _lock = lock(ports, place)?;
        for path in &found {
            delete(ports.files, path).map_err(|error| unwritable(path, &error))?;
        }
    }
    Ok(match models {
        0 => String::new(),
        1 => "1 model has a Polars step: the environment is downloaded again when it runs\n"
            .to_owned(),
        _ => format!(
            "{models} models have a Polars step: the environment is downloaded again when one of \
             them runs\n"
        ),
    })
}

/// The environment at `place` as it is now, for a project with `models` models with a Polars
/// step.
fn show(
    ports: &Ports<'_>,
    place: &Place,
    env: &[(String, String)],
    models: usize,
) -> PythonEnvironment {
    let found = versions(ports, place, env);
    let bytes = found.as_ref().map(|_| size(ports.files, &place.directory));
    let (python, polars) = found.map(|found| (found.python, found.polars)).unzip();
    PythonEnvironment {
        exists: python.is_some(),
        path: place.directory.display().to_string(),
        polars_models: i64::try_from(models).unwrap_or(i64::MAX),
        python_version: python,
        polars_version: polars,
        bytes: bytes.map(|bytes| i64::try_from(bytes).unwrap_or(i64::MAX)),
    }
}

/// The bytes of the files under `path`, following no link; what cannot be read counts as 0.
fn size(files: &dyn FileSystem, path: &Path) -> u64 {
    match files.entry(path) {
        Ok(entry) if entry.kind == EntryKind::Directory => files
            .list_dir(path)
            .unwrap_or_default()
            .iter()
            .map(|entry| size(files, entry))
            .fold(0, u64::saturating_add),
        Ok(entry) => entry.size,
        Err(_) => 0,
    }
}

/// `shown` for a person: the same content, one line each.
fn described(shown: &PythonEnvironment) -> String {
    let state = if shown.exists {
        "installed"
    } else {
        "not installed"
    };
    let mut text = format!("environment: {state}\npath: {}\n", shown.path);
    // Writing to a `String` cannot fail.
    if let Some(version) = &shown.python_version {
        let _ = writeln!(text, "python: {version}");
    }
    if let Some(version) = &shown.polars_version {
        let _ = writeln!(text, "polars: {version}");
    }
    if let Some(bytes) = shown.bytes {
        let _ = writeln!(text, "size: {bytes} bytes");
    }
    let _ = writeln!(text, "models with a Polars step: {}", shown.polars_models);
    text
}
