//! The unit tests of the installer.

use std::collections::BTreeMap;
use std::path::Path;

#[cfg(unix)]
use super::super::file_system::executable;
use super::{Pin, check_archive, download, host_of, uv_failure};
#[cfg(unix)]
use super::{RealPythonInstaller, run_uv};
#[cfg(unix)]
use crate::PythonInstaller;
use crate::{
    Connection, HttpRequest, HttpResponse, Message, Network, PortError, PythonInstallError,
};

/// A network that answers each address with a status, a `Location` and a body.
struct Answers(BTreeMap<&'static str, (u16, &'static str, &'static str)>);

impl Network for Answers {
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError> {
        let (status, location, body) = self
            .0
            .get(request.url.as_str())
            .ok_or_else(|| PortError::Failed(Message::said(&request.url)))?;
        Ok(HttpResponse {
            status: *status,
            headers: vec![("location".to_owned(), (*location).to_owned())],
            body: body.as_bytes().to_vec(),
        })
    }

    fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
        Err(PortError::Failed(Message::said(host)))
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
            Err(error) => assert_eq!(error.host, expected),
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
            assert!(
                detail.to_string().ends_with("Caused by: dns error"),
                "{detail}"
            );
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
    assert_eq!(host_of("https://pypi.org/simple"), "pypi.org");
    assert_eq!(host_of("https://127.0.0.1:8080/x"), "127.0.0.1");
    assert_eq!(host_of("https://pypi.org`: x"), "pypi.org");
}

/// `uv` runs in the directory of the environment, reads no configuration of the user, and
/// its failure is that of the installation.
#[cfg(unix)]
#[test]
fn mg_req_0681_uv_gets_its_own_settings_and_its_failure_is_told() {
    let home = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-uv");
    let uv = home.join("uv");
    let script = "#!/bin/sh\n[ \"$1\" = venv ] || { echo 'error: no solution' >&2; exit 2; }\n\
                  { echo \"$*\"; pwd; env | grep ^UV_ | sort; echo \"${HOME-none}\"; } > seen\n";
    std::fs::write(&uv, script).unwrap();
    executable(&uv).unwrap();
    let run = |args: &[&str]| once_free(|| run_uv(&uv, args, &home, &home.join("cache")));
    run(&["venv", "here"]).unwrap();
    let shown = home.display();
    // The shell says the folder without its links, which the temporary one has on macOS.
    let real = home.canonicalize().unwrap();
    let real = real.display();
    assert_eq!(
        std::fs::read_to_string(home.join("seen")).unwrap(),
        format!(
            "venv here\n{real}\nUV_CACHE_DIR={shown}/cache\nUV_MANAGED_PYTHON=1\n\
             UV_NO_CONFIG=1\nUV_NO_PROGRESS=1\nUV_PYTHON_INSTALL_DIR={shown}/base\n\
             UV_SYSTEM_CERTS=1\nnone\n"
        )
    );
    let error = run(&["pip"]).unwrap_err();
    let error = format!("{error:?}");
    assert!(error.contains("no solution"), "{error}");
}

/// Only an environment that holds the Python it was made from is one Mergus created.
#[test]
fn mg_req_0681_an_environment_of_mergus_holds_its_own_python() {
    let home = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-managed");
    let interpreter = home.join("bin").join("python");
    let managed = |settings: &str| {
        std::fs::write(home.join("pyvenv.cfg"), settings).unwrap();
        super::confinement::managed(&interpreter)
    };
    assert_eq!(super::confinement::managed(&interpreter), None);
    let base = home.join("base").join("cpython").display().to_string();
    let own = format!("home = {base}\nversion = 3\n");
    assert_eq!(managed(&own), Some(home.to_path_buf()));
    assert_eq!(managed(&format!("other = {base}\n")), None);
    assert_eq!(managed("home = /usr/bin\n"), None);
}

/// Runs `work` until no child another test forks holds the program it starts open.
#[cfg(unix)]
fn once_free<T, E: std::fmt::Debug>(work: impl Fn() -> Result<T, E>) -> Result<T, E> {
    loop {
        match work() {
            Err(error) if format!("{error:?}").contains("os error 26") => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            result => return result,
        }
    }
}

/// The `uv` that is there is used: it installs the recorded Python, makes the environment and
/// fills it with the recorded packages, each with its hash.
#[cfg(unix)]
#[test]
fn mg_req_0681_an_environment_is_installed_with_the_recorded_versions() {
    let Some(pin) = super::python_pins::current() else {
        return;
    };
    let home = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-install");
    let (tools, directory) = (home.join("tools"), home.join("python"));
    std::fs::create_dir_all(&tools).unwrap();
    let uv = tools.join(format!("uv-{}", super::python_pins::UV_VERSION));
    let script = "#!/bin/sh\nmkdir -p uv-cache\necho \"$*\" >> asked\n";
    std::fs::write(&uv, script).unwrap();
    executable(&uv).unwrap();
    once_free(|| RealPythonInstaller.install(&directory, &tools)).unwrap();
    let requirements = directory.join("requirements.txt");
    let recorded = std::fs::read_to_string(&requirements).unwrap();
    assert_eq!(recorded, pin.requirements());
    let (version, here) = (super::python_pins::PYTHON_VERSION, directory.display());
    assert_eq!(
        std::fs::read_to_string(directory.join("asked")).unwrap(),
        format!(
            "python install {version} --no-bin --no-registry\n\
             venv --allow-existing --no-project --python {version} {here}\n\
             pip install --python {here}/bin/python --require-hashes --no-deps \
             --only-binary :all: --index-url {} --requirement {}\n",
            super::INDEX,
            requirements.display()
        )
    );
    assert!(!directory.join("uv-cache").exists());
}

/// The versions are what the interpreter says, and its last word when it fails.
#[cfg(unix)]
#[test]
fn mg_req_0681_an_interpreter_says_its_versions() {
    let home = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-versions");
    let versions = |name: &str, script: &str| {
        let interpreter = home.join(name);
        std::fs::write(&interpreter, format!("#!/bin/sh\n{script}\n")).unwrap();
        executable(&interpreter).unwrap();
        once_free(|| RealPythonInstaller.versions(&interpreter, &[]))
    };
    let said = r#"echo '{"python": "3.14.0", "polars": "1.40.0"}'"#;
    let known = versions("good", said).unwrap();
    assert_eq!(
        (known.python.as_str(), known.polars.as_str()),
        ("3.14.0", "1.40.0")
    );
    let error = versions("bad", "printf 'one\\ntwo\\n' >&2; exit 1").unwrap_err();
    assert_eq!(
        error.to_string(),
        PortError::Failed(mergus_ports::Message::said("two")).to_string()
    );
}

#[test]
fn mg_req_0681_an_archive_of_another_hash_is_refused() {
    let pin = Pin {
        os: "any",
        arch: "any",
        uv_archive: "uv.tar.gz",
        uv_sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        runtime_sha256: &[],
    };
    assert!(check_archive(b"abc", &pin, "a.test").is_ok());
    let refused = check_archive(b"abd", &pin, "a.test");
    assert!(matches!(refused, Err(PythonInstallError::Failed(_))));
}
