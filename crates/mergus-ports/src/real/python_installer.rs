//! The managed Python environment, created with the recorded `uv` (MG-REQ-0681).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::python_pins::{self, Pin};
use super::{RealNetwork, RealPython, confinement, uv_archive};
use crate::{
    HttpRequest, Network, PortError, Python, PythonInstallError, PythonInstaller, PythonVersions,
};

/// Where the releases of `uv` are.
const UV_RELEASES: &str = "https://github.com/astral-sh/uv/releases/download";

/// The index `polars` is installed from.
const INDEX: &str = "https://pypi.org/simple";

/// How long one request of the download of `uv` may take.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

/// How many redirects the download of `uv` follows: a release file is served by another host.
const REDIRECTS: usize = 5;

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
            PythonInstallError::Failed(format!(
                "no Python environment is recorded for {} on {}",
                std::env::consts::OS,
                std::env::consts::ARCH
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
            let last = stderr.trim().lines().last().unwrap_or("it stopped");
            return Err(PortError::Failed(last.to_owned()));
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|error| PortError::Failed(format!("it does not report its versions: {error}")))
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
    let archive = download(&RealNetwork::new(), &url)?;
    let found = format!("{:x}", Sha256::digest(&archive));
    if found != pin.uv_sha256 {
        return Err(PythonInstallError::Failed(format!(
            "`{}` of `{}` has the SHA-256 {found}, not the recorded {}",
            pin.uv_archive,
            host(&url),
            pin.uv_sha256
        )));
    }
    let contents = uv_archive::program(pin.uv_archive, &archive, &format!("uv{suffix}"))
        .map_err(|error| PythonInstallError::Failed(format!("`{}`: {error}", pin.uv_archive)))?;
    create_dir(uv)?;
    // Renamed once it is whole, so an interrupted download leaves no `uv` that looks complete.
    let partial = uv.join(format!("uv-{version}.partial"));
    write(&partial, &contents)?;
    executable(&partial).map_err(|error| unwritable(&partial, &error))?;
    std::fs::rename(&partial, &program).map_err(|error| unwritable(&program, &error))?;
    Ok(program)
}

/// The body of `url`, following up to [`REDIRECTS`] redirects, over HTTPS only.
fn download(network: &dyn Network, url: &str) -> Result<Vec<u8>, PythonInstallError> {
    let mut url = url.to_owned();
    for _ in 0..=REDIRECTS {
        let request = HttpRequest {
            method: "GET".to_owned(),
            url: url.clone(),
            headers: vec![("User-Agent".to_owned(), "mergus".to_owned())],
            body: Vec::new(),
        };
        let unreachable = |detail: String| PythonInstallError::Unreachable {
            host: host(&url),
            detail,
        };
        let response = network
            .http_within(&request, DOWNLOAD_TIMEOUT)
            .map_err(|error| unreachable(error.to_string()))?;
        let location = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("location"))
            .map(|(_, value)| value.clone());
        match (response.status, location) {
            (200, _) => return Ok(response.body),
            (300..=399, Some(next)) if next.starts_with("https://") => url = next,
            (status, _) => return Err(unreachable(format!("it answered {status}"))),
        }
    }
    Err(PythonInstallError::Unreachable {
        host: host(&url),
        detail: "too many redirects".to_owned(),
    })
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
        .map_err(|error| PythonInstallError::Failed(format!("`uv` cannot be run: {error}")))?;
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
            detail,
        };
    }
    match stderr.find("https://").and_then(|at| stderr.get(at..)) {
        Some(url) => PythonInstallError::Unreachable {
            host: host(url),
            detail,
        },
        None => PythonInstallError::Failed(format!("`uv` failed: {detail}")),
    }
}

/// The host of `url`, an address that starts with `https://`.
fn host(url: &str) -> String {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    rest.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .collect()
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
        detail: error.to_string(),
    }
}

/// Lets the file at `path` be run.
#[cfg(unix)]
fn executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

/// A file ending in `.exe` can be run.
#[cfg(not(unix))]
fn executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use super::{download, host, uv_failure};
    use crate::{
        Connection, HttpRequest, HttpResponse, Network, Place, PortError, PortName,
        PythonInstallError,
    };

    /// A network that answers each address with a status, a `Location` and a body.
    struct Answers(BTreeMap<&'static str, (u16, &'static str, &'static str)>);

    fn unknown(host: &str) -> PortError {
        let place = Place::new(PortName::Network, "connect to", host);
        PortError::Unreachable(place.because("no such host"))
    }

    impl Network for Answers {
        fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError> {
            let (status, location, body) = self
                .0
                .get(request.url.as_str())
                .ok_or_else(|| unknown(&host(&request.url)))?;
            Ok(HttpResponse {
                status: *status,
                headers: vec![("location".to_owned(), (*location).to_owned())],
                body: body.as_bytes().to_vec(),
            })
        }

        fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
            Err(unknown(host))
        }
    }

    #[test]
    fn mg_req_0681_5_a_failed_download_names_the_host() {
        let network = Answers(BTreeMap::from([
            ("https://a.test/uv", (302, "https://b.test/uv", "")),
            ("https://b.test/uv", (200, "", "uv")),
            ("https://a.test/plain", (302, "http://b.test/uv", "")),
            ("https://a.test/loop", (302, "https://a.test/loop", "")),
            ("https://a.test/gone", (302, "https://c.test/gone", "")),
        ]));
        assert_eq!(download(&network, "https://a.test/uv").unwrap(), b"uv");
        for (url, expected) in [
            ("https://a.test/plain", "a.test"),
            ("https://a.test/loop", "a.test"),
            ("https://a.test/gone", "c.test"),
        ] {
            match download(&network, url) {
                Err(PythonInstallError::Unreachable { host, .. }) => assert_eq!(host, expected),
                other => panic!("{url}: {other:?}"),
            }
        }
    }

    #[test]
    fn mg_req_0681_5_a_failure_of_uv_names_the_host_or_the_file() {
        let home = std::env::temp_dir();
        let file = home.join("base").display().to_string();
        let offline = "error: Failed to fetch: `https://pypi.org/simple/polars/`\n  \
                       Caused by: dns error";
        match uv_failure(offline, &home) {
            PythonInstallError::Unreachable { host, detail } => {
                assert_eq!(host, "pypi.org");
                assert!(detail.ends_with("Caused by: dns error"), "{detail}");
            }
            other => panic!("{other:?}"),
        }
        let full = format!("error: failed to create `{file}`: No space left on device");
        match uv_failure(&full, &home) {
            PythonInstallError::Unwritable { path, .. } => assert_eq!(path, Path::new(&file)),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            uv_failure("error: no solution", &home),
            PythonInstallError::Failed(_)
        ));
    }

    #[test]
    fn the_host_of_an_address_ends_before_its_port_and_path() {
        assert_eq!(host("https://pypi.org/simple"), "pypi.org");
        assert_eq!(host("https://127.0.0.1:8080/x"), "127.0.0.1");
        assert_eq!(host("https://pypi.org`: x"), "pypi.org");
    }
}
