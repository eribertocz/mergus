//! The managed Python environment, created with the recorded `uv` (MG-REQ-0681).

use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use super::file_system::executable;
use super::python_pins::{self, Pin};
use super::{RealNetwork, RealPython, confinement};
use crate::{
    Message, PortError, Python, PythonInstallError, PythonInstaller, PythonVersions, Undownloaded,
    download, host_of, message, program_in,
};

/// Where the releases of `uv` are.
const UV_RELEASES: &str = "https://github.com/astral-sh/uv/releases/download";

/// The index `polars` is installed from.
const INDEX: &str = "https://pypi.org/simple";

/// The variables of this process that `uv` gets: for the network, and what Windows needs.
const PASSED: [&str; 15] = [
    "ALL_PROXY",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_ARCHITEW6432",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "all_proxy",
    "https_proxy",
    "no_proxy",
];

/// What an operating system says when a file cannot be written.
const UNWRITABLE: [&str; 5] = [
    "Permission denied",
    "Access is denied",
    "No space left",
    "not enough space",
    "Read-only file system",
];

/// The program that prints the versions of the interpreter that runs it, as the JSON of
/// [`PythonVersions`]. `-S` kept `site` out, so it adds the interpreter's own packages.
const VERSIONS: &str = "import json, platform, site\n\
                        site.main()\n\
                        import polars\n\
                        versions = {'python': platform.python_version(), 'polars': polars.__version__}\n\
                        print(json.dumps(versions))\n";

/// Creates environments with `uv` and opens the interpreters of this machine.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealPythonInstaller;

impl PythonInstaller for RealPythonInstaller {
    fn recorded(&self) -> PythonVersions {
        PythonVersions {
            python: python_pins::PYTHON_VERSION.to_owned(),
            polars: python_pins::POLARS_VERSION.to_owned(),
        }
    }

    fn interpreter(&self, directory: &Path) -> PathBuf {
        if cfg!(windows) {
            directory.join("Scripts").join("python.exe")
        } else {
            directory.join("bin").join("python")
        }
    }

    fn install(&self, directory: &Path, uv: &Path) -> Result<(), PythonInstallError> {
        let pin = python_pins::current().ok_or_else(|| {
            PythonInstallError::Failed(message!(
                "ports-python-not-recorded",
                system = std::env::consts::OS,
                processor = std::env::consts::ARCH
            ))
        })?;
        let uv = uv_program(uv, pin)?;
        create_dir(directory)?;
        let requirements = directory.join("requirements.txt");
        write(&requirements, pin.requirements().as_bytes())?;
        let cache = directory.join("uv-cache");
        let run = |args: &[&str]| run_uv(&uv, args, directory, &cache);
        let version = python_pins::PYTHON_VERSION;
        run(&["python", "install", version, "--no-bin", "--no-registry"])?;
        let here = directory.display().to_string();
        run(&[
            "venv",
            "--allow-existing",
            "--no-project",
            "--python",
            version,
            &here,
        ])?;
        let interpreter = self.interpreter(directory).display().to_string();
        let requirements = requirements.display().to_string();
        run(&[
            "pip",
            "install",
            "--python",
            &interpreter,
            "--require-hashes",
            "--no-deps",
            "--only-binary",
            ":all:",
            "--index-url",
            INDEX,
            "--requirement",
            &requirements,
        ])?;
        std::fs::remove_dir_all(&cache).map_err(|error| unwritable(&cache, &error))
    }

    fn versions(
        &self,
        interpreter: &Path,
        env: &[(String, String)],
    ) -> Result<PythonVersions, PortError> {
        let python = at(interpreter, env.to_vec())?;
        let current = interpreter.parent().unwrap_or(Path::new("."));
        let output = python.run(VERSIONS, &[], current)?;
        if output.code != Some(0) {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let last = stderr.trim().lines().last();
            let stopped = || message!("ports-why-stopped");
            return Err(PortError::Failed(last.map_or_else(stopped, Message::said)));
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|error| PortError::Failed(message!("ports-why-no-versions", error)))
    }

    fn open(
        &self,
        interpreter: &Path,
        env: Vec<(String, String)>,
    ) -> Result<Box<dyn Python>, PortError> {
        let managed = confinement::managed(interpreter);
        Ok(Box::new(at(interpreter, env)?.managed_in(managed)))
    }
}

/// The interpreter at the path `interpreter` and no other.
fn at(interpreter: &Path, env: Vec<(String, String)>) -> Result<RealPython, PortError> {
    RealPython::locate(Some(interpreter), Path::new(""), env)
}

/// The `uv` of the version recorded, in the directory `uv`, downloaded when it is not there.
fn uv_program(uv: &Path, pin: &Pin) -> Result<PathBuf, PythonInstallError> {
    let suffix = std::env::consts::EXE_SUFFIX;
    let version = python_pins::UV_VERSION;
    let program = uv.join(format!("uv-{version}{suffix}"));
    if program.is_file() {
        return Ok(program);
    }
    let url = format!("{UV_RELEASES}/{version}/{}", pin.uv_archive);
    let archive = download(&RealNetwork::new(), &url).map_err(|error| {
        let Undownloaded { host, detail } = error;
        PythonInstallError::Unreachable { host, detail }
    })?;
    check_archive(&archive, pin, &host_of(&url))?;
    let contents =
        program_in(pin.uv_archive, &archive, &format!("uv{suffix}")).map_err(|error| {
            PythonInstallError::Failed(message!(
                "ports-of-archive",
                archive = pin.uv_archive,
                error
            ))
        })?;
    create_dir(uv)?;
    // Renamed once it is whole, so an interrupted download leaves no `uv` that looks complete.
    let partial = uv.join(format!("uv-{version}.partial"));
    write(&partial, &contents)?;
    executable(&partial).map_err(|error| unwritable(&partial, &error))?;
    std::fs::rename(&partial, &program).map_err(|error| unwritable(&program, &error))?;
    Ok(program)
}

/// Checks that `archive`, which `host` sent, is the one that `pin` records.
fn check_archive(archive: &[u8], pin: &Pin, host: &str) -> Result<(), PythonInstallError> {
    let found = format!("{:x}", Sha256::digest(archive));
    if found == pin.uv_sha256 {
        return Ok(());
    }
    Err(PythonInstallError::Failed(message!(
        "ports-wrong-sha",
        archive = pin.uv_archive,
        host,
        found,
        recorded = pin.uv_sha256
    )))
}

/// Runs `uv` with `args`. It reads no configuration of the user or of a project, uses only
/// the Python it installs under `directory`, and keeps its cache in `cache`.
fn run_uv(
    uv: &Path,
    args: &[&str],
    directory: &Path,
    cache: &Path,
) -> Result<(), PythonInstallError> {
    let passed = PASSED
        .iter()
        .filter_map(|name| Some((*name, std::env::var_os(name)?)));
    let output = Command::new(uv)
        .args(args)
        .current_dir(directory)
        .env_clear()
        .envs(passed)
        .env("UV_NO_CONFIG", "1")
        .env("UV_NO_PROGRESS", "1")
        .env("UV_MANAGED_PYTHON", "1")
        .env("UV_SYSTEM_CERTS", "1")
        .env("UV_CACHE_DIR", cache)
        .env("UV_PYTHON_INSTALL_DIR", directory.join(confinement::BASE))
        .output()
        .map_err(|error| PythonInstallError::Failed(message!("ports-uv-cannot-run", error)))?;
    if output.status.success() {
        return Ok(());
    }
    Err(uv_failure(
        &String::from_utf8_lossy(&output.stderr),
        directory,
    ))
}

/// The failure `uv` describes in `stderr`: a file it could not write, else the host of the
/// address it names, else its own words.
fn uv_failure(stderr: &str, directory: &Path) -> PythonInstallError {
    let detail = stderr.split_whitespace().collect::<Vec<_>>().join(" ");
    if UNWRITABLE.iter().any(|text| stderr.contains(text)) {
        let path = stderr
            .split('`')
            .skip(1)
            .step_by(2)
            .map(Path::new)
            .find(|path| path.is_absolute())
            .unwrap_or(directory);
        return PythonInstallError::Unwritable {
            path: path.to_path_buf(),
            detail: detail.into(),
        };
    }
    match stderr.find("https://").and_then(|at| stderr.get(at..)) {
        Some(url) => PythonInstallError::Unreachable {
            host: host_of(url),
            detail: detail.into(),
        },
        None => PythonInstallError::Failed(message!("ports-uv-failed", detail)),
    }
}

fn create_dir(path: &Path) -> Result<(), PythonInstallError> {
    std::fs::create_dir_all(path).map_err(|error| unwritable(path, &error))
}

fn write(path: &Path, contents: &[u8]) -> Result<(), PythonInstallError> {
    std::fs::write(path, contents).map_err(|error| unwritable(path, &error))
}

fn unwritable(path: &Path, error: &std::io::Error) -> PythonInstallError {
    PythonInstallError::Unwritable {
        path: path.to_path_buf(),
        detail: error.into(),
    }
}

#[cfg(test)]
mod tests;
