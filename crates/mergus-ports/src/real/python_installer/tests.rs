//! The unit tests of the installer.

use std::collections::BTreeMap;
use std::path::Path;

use super::{download, host, uv_failure};
#[cfg(unix)]
use super::{executable, run_uv};
use crate::{Connection, HttpRequest, HttpResponse, Network, PortError, PythonInstallError};

/// A network that answers each address with a status, a `Location` and a body.
struct Answers(BTreeMap<&'static str, (u16, &'static str, &'static str)>);

impl Network for Answers {
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError> {
        let (status, location, body) = self
            .0
            .get(request.url.as_str())
            .ok_or_else(|| PortError::Failed(request.url.clone()))?;
        Ok(HttpResponse {
            status: *status,
            headers: vec![("location".to_owned(), (*location).to_owned())],
            body: body.as_bytes().to_vec(),
        })
    }

    fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
        Err(PortError::Failed(host.to_owned()))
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

/// `uv` runs in the directory of the environment, reads no configuration of the user, and
/// its failure is that of the installation.
#[cfg(unix)]
#[test]
fn mg_req_0681_uv_gets_its_own_settings_and_its_failure_is_told() {
    let home = std::env::temp_dir()
        .join("mergus-ports-tests")
        .join(format!("uv-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let uv = home.join("uv");
    let script = "#!/bin/sh\n[ \"$1\" = venv ] || { echo 'error: no solution' >&2; exit 2; }\n\
                  { echo \"$*\"; pwd; env | grep ^UV_ | sort; echo \"${HOME-none}\"; } > seen\n";
    std::fs::write(&uv, script).unwrap();
    executable(&uv).unwrap();
    // The file may still be open in a child another test forks: it is then busy.
    let run = |args: &[&str]| loop {
        match run_uv(&uv, args, &home, &home.join("cache")) {
            Err(error) if error.to_string().contains("os error 26") => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            result => return result,
        }
    };
    run(&["venv", "here"]).unwrap();
    let shown = home.display();
    assert_eq!(
        std::fs::read_to_string(home.join("seen")).unwrap(),
        format!(
            "venv here\n{shown}\nUV_CACHE_DIR={shown}/cache\nUV_MANAGED_PYTHON=1\n\
             UV_NO_CONFIG=1\nUV_NO_PROGRESS=1\nUV_PYTHON_INSTALL_DIR={shown}/base\n\
             UV_SYSTEM_CERTS=1\nnone\n"
        )
    );
    let error = run(&["pip"]).unwrap_err().to_string();
    assert!(error.contains("no solution"), "{error}");
    std::fs::remove_dir_all(&home).unwrap();
}
