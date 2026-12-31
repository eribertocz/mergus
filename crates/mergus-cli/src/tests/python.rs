//! MG-REQ-0681, MG-REQ-0682 and MG-REQ-0683 on simulated ports: when the managed environment
//! is created, and `mergus python`.
// size: one harness: a simulated Python, and each command that asks for it

use std::path::{Path, PathBuf};

use mergus_ports::{FileSystem, PythonInstallError, PythonInstaller, PythonVersions};
use mergus_runtime::CancelToken;
use mergus_sim::{SimFileSystem, SimKeychain, SimPythonInstaller, SimRandom};
use serde_json::{Value, json};

use super::{
    CACHE_DIR, NoInput, OPS_DATABASE, Outcome, PROJECT, ROOT, Setup, extended, project, storing,
};

/// A model with one Polars step.
const POLARS: [(&str, &str); 2] = [
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {python: {file: orders.py, function: orders}}\n\
         columns: {id: int64}\n",
    ),
    (
        "code/models/orders.py",
        "import polars as pl\n\n\ndef orders() -> pl.DataFrame:\n    \
         return pl.DataFrame({\"id\": [1]})\n",
    ),
];

/// The configuration of a project that sets its own interpreter.
const CONFIGURED: &str = "name = \"sales\"\n[python]\ninterpreter = \"tools/python\"\n";

impl Setup<'_> {
    /// Runs the binary on simulated ports, a DuckDB in memory and the Pythons of `python`.
    fn run_with_python(&self, python: &dyn PythonInstaller) -> Outcome {
        self.run_with_python_until(python, CancelToken::new())
    }

    /// [`Setup::run_with_python`], with `cancel` as the token of the run.
    fn run_with_python_until(&self, python: &dyn PythonInstaller, cancel: CancelToken) -> Outcome {
        let database = extended();
        let children = (
            &super::publish::FakeMenura as &dyn mergus_ports::Process,
            python,
        );
        let (keys, ops) = (SimKeychain::new(), &*OPS_DATABASE);
        self.run_all_ports(
            None,
            (&keys, &NoInput),
            Some(&database),
            cancel,
            children,
            ops,
        )
    }
}

/// Runs `mergus <args>` in `cwd` of `files`, with the Pythons of `python`.
fn mergus_in(
    files: &SimFileSystem,
    cwd: &str,
    python: &dyn PythonInstaller,
    args: &[&str],
) -> Outcome {
    let random = SimRandom::new(7);
    Setup {
        files,
        cwd,
        args,
        vars: &[],
        random: &random,
        seed: 7,
        input: None,
        terminal: false,
    }
    .run_with_python(python)
}

fn mergus(files: &SimFileSystem, python: &dyn PythonInstaller, args: &[&str]) -> Outcome {
    mergus_in(files, ROOT, python, args)
}

/// The directory of the environments under the cache directory `cache`.
fn environments(cache: &Path) -> PathBuf {
    cache.join("python")
}

/// The managed environment under the user cache directory.
fn managed() -> PathBuf {
    environments(&Path::new(CACHE_DIR).join("mergus")).join(env!("CARGO_PKG_VERSION"))
}

/// The `python` member of the result of `outcome`.
fn result(outcome: &Outcome) -> Value {
    outcome.of("run_finished")[0]["result"]["python"].clone()
}

/// The code and the message of the only diagnostic of `outcome`.
fn diagnostic(outcome: &Outcome) -> (String, String) {
    let found = outcome.of("diagnostic");
    assert_eq!(found.len(), 1, "{outcome:?}");
    let text = |key: &str| found[0][key].as_str().unwrap().to_owned();
    (text("code"), text("message"))
}

/// The versions with the `polars` version `polars`.
fn versions(polars: &str) -> PythonVersions {
    PythonVersions {
        python: SimPythonInstaller::PYTHON.to_owned(),
        polars: polars.to_owned(),
    }
}

#[test]
fn mg_req_0681_1_a_run_creates_the_environment_once() {
    let files = project(&[("code/project.toml", PROJECT), POLARS[0], POLARS[1]]);
    let python = SimPythonInstaller::new(&files);
    // Reading the project creates nothing.
    for args in [
        &["validate"][..],
        &["status"],
        &["ls"],
        &["why", "rates"],
        &["explain", "rates"],
    ] {
        mergus(&files, &python, args);
    }
    assert_eq!(python.installs(), Vec::<PathBuf>::new());
    // A plan does it as the run it is made for.
    mergus(&files, &python, &["plan"]);
    assert_eq!(python.installs(), [managed()]);
    mergus(&files, &python, &["run"]);
    assert_eq!(python.installs(), [managed()]);
    // MG-REQ-0681.4: each use checks the versions.
    let before = python.checks().len();
    let outcome = mergus(&files, &python, &["validate", "--json"]);
    assert!(outcome.of("diagnostic").is_empty(), "{outcome:?}");
    assert_eq!(python.checks().len(), before + 1);
}

#[test]
fn mg_req_0681_4_a_different_or_incomplete_environment_is_created_again() {
    let files = project(&[("code/project.toml", PROJECT), POLARS[0], POLARS[1]]);
    let python = SimPythonInstaller::new(&files);
    let install = || mergus(&files, &python, &["python", "install"]);
    assert_eq!(install().exit, 0);
    let interpreter = python.interpreter(&managed());

    python.place(&interpreter, &versions("2.1.0")).unwrap();
    assert_eq!(install().exit, 0);
    assert_eq!(python.installs().len(), 2);

    files.remove_file(&interpreter).unwrap();
    assert_eq!(install().exit, 0);
    assert_eq!(python.installs().len(), 3);

    files.remove_file(&managed().join("complete")).unwrap();
    assert_eq!(install().exit, 0);
    assert_eq!(python.installs().len(), 4);
}

#[test]
fn mg_req_0681_5_a_failed_creation_is_typed_and_leaves_nothing() {
    let files = project(&[("code/project.toml", PROJECT), POLARS[0], POLARS[1]]);
    let python = SimPythonInstaller::new(&files);
    let cache = Path::new(CACHE_DIR).join("mergus").display().to_string();
    let unwritable = managed().join("base");
    for (error, named) in [
        (
            PythonInstallError::Unreachable {
                host: "github.com".to_owned(),
                detail: "connection refused".to_owned().into(),
            },
            "github.com".to_owned(),
        ),
        (
            PythonInstallError::Unwritable {
                path: unwritable.clone(),
                detail: "No space left on device".to_owned().into(),
            },
            unwritable.display().to_string(),
        ),
    ] {
        python.fail(error);
        let outcome = mergus(&files, &python, &["run", "--json"]);
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        let (code, message) = diagnostic(&outcome);
        assert_eq!(code, "MG-0642");
        assert!(message.contains(&named), "{message}");
        assert!(message.contains(&cache), "{message}");
        assert!(outcome.of("step_started").is_empty(), "{outcome:?}");
        assert!(!files.exists(&managed()).unwrap());
    }
    // Nothing is left that stops the next creation.
    assert_eq!(mergus(&files, &python, &["python", "install"]).exit, 0);
}

/// MG-REQ-0708: Ctrl-C while the environment is created cancels the command, whatever the
/// creation failed with; without it, each command fails with the error of the creation.
#[test]
fn mg_req_0708_a_cancelled_creation_cancels_the_command() {
    let files = project(&[("code/project.toml", PROJECT), POLARS[0], POLARS[1]]);
    let python = SimPythonInstaller::new(&files);
    for args in [
        &["run", "--json"][..],
        &["plan", "--json"],
        &["preview", "intermediate.orders", "--json"],
    ] {
        for cancelled in [true, false] {
            python.fail(PythonInstallError::Unreachable {
                host: "github.com".to_owned(),
                detail: "the download stopped".to_owned().into(),
            });
            let cancel = CancelToken::new();
            if cancelled {
                cancel.cancel();
            }
            let random = SimRandom::new(7);
            let setup = Setup {
                files: &files,
                cwd: ROOT,
                args,
                vars: &[],
                random: &random,
                seed: 7,
                input: None,
                terminal: false,
            };
            let outcome = setup.run_with_python_until(&python, cancel);
            if cancelled {
                assert_eq!(outcome.exit, 7, "{args:?}: {outcome:?}");
                assert!(outcome.of("diagnostic").is_empty(), "{outcome:?}");
            } else {
                assert_eq!(outcome.exit, 1, "{args:?}: {outcome:?}");
                assert_eq!(diagnostic(&outcome).0, "MG-0642", "{args:?}");
            }
        }
    }
}

#[test]
fn mg_req_0680_a_preview_says_why_there_is_no_python_unless_it_is_cancelled() {
    let files = project(&[("code/project.toml", PROJECT), POLARS[0], POLARS[1]]);
    let python = SimPythonInstaller::new(&files);
    let random = SimRandom::new(7);
    let setup = Setup {
        files: &files,
        cwd: ROOT,
        args: &["preview", "intermediate.orders", "--json"],
        vars: &[],
        random: &random,
        seed: 7,
        input: None,
        terminal: false,
    };
    let unreachable = || PythonInstallError::Unreachable {
        host: "github.com".to_owned(),
        detail: "connection refused".to_owned().into(),
    };
    python.fail(unreachable());
    let failed = setup.run_with_python(&python);
    assert_eq!(failed.exit, 1, "{failed:?}");
    assert_eq!(diagnostic(&failed).0, "MG-0642");

    let cancel = CancelToken::new();
    cancel.cancel();
    python.fail(unreachable());
    let cancelled = setup.run_with_python_until(&python, cancel);
    assert_eq!(cancelled.exit, 7, "{cancelled:?}");
}

#[test]
fn mg_req_0681_6_older_environments_are_removed() {
    let files = project(&[("code/project.toml", PROJECT)]);
    let python = SimPythonInstaller::new(&files);
    let directory = environments(&Path::new(CACHE_DIR).join("mergus"));
    for name in ["0.1.0", "999.0.0", "notes"] {
        files.create_dir_all(&directory.join(name)).unwrap();
    }
    assert_eq!(mergus(&files, &python, &["python", "install"]).exit, 0);
    assert!(!files.exists(&directory.join("0.1.0")).unwrap());
    assert!(files.exists(&directory.join("999.0.0")).unwrap());
    assert!(files.exists(&directory.join("notes")).unwrap());
}

#[test]
fn mg_req_0681_7_a_project_without_polars_starts_no_python() {
    let files = storing(project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id"),
    ]));
    let python = SimPythonInstaller::new(&files);
    for args in [&["run"][..], &["validate"], &["status"], &["plan"]] {
        mergus(&files, &python, args);
    }
    assert!(python.installs().is_empty() && python.checks().is_empty());
    let managed = environments(&Path::new(CACHE_DIR).join("mergus"));
    assert!(!files.exists(&managed).unwrap());
}

#[test]
fn mg_req_0682_configured_interpreter_must_match() {
    let files = project(&[("code/project.toml", CONFIGURED), POLARS[0], POLARS[1]]);
    let python = SimPythonInstaller::new(&files);
    let interpreter = Path::new(ROOT).join("tools/python");

    // Another `polars`: the error names both versions and the two fixes.
    python.place(&interpreter, &versions("2.1.0")).unwrap();
    let outcome = mergus(&files, &python, &["run", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let (code, message) = diagnostic(&outcome);
    assert_eq!(code, "MG-0643");
    for part in [
        "polars 2.1.0",
        "install polars 2.2.0",
        "remove `[python] interpreter`",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
    assert!(outcome.of("step_started").is_empty(), "{outcome:?}");

    // The recorded `polars`, whatever the Python: it is used, and nothing is created.
    let matching = PythonVersions {
        python: "3.12.1".to_owned(),
        polars: SimPythonInstaller::POLARS.to_owned(),
    };
    python.place(&interpreter, &matching).unwrap();
    let outcome = mergus(&files, &python, &["validate", "--json"]);
    assert!(outcome.of("diagnostic").is_empty(), "{outcome:?}");
    let outcome = mergus(&files, &python, &["run", "--json"]);
    let codes: Vec<Value> = outcome
        .of("diagnostic")
        .iter()
        .map(|found| found["code"].clone())
        .collect();
    assert!(!codes.contains(&json!("MG-0643")), "{outcome:?}");
    assert!(python.installs().is_empty());
}

#[test]
fn mg_req_0683_python_status_install_remove() {
    let files = project(&[("code/project.toml", PROJECT), POLARS[0], POLARS[1]]);
    let python = SimPythonInstaller::new(&files);
    let run = |args: &[&str]| mergus(&files, &python, args);
    let path = managed().display().to_string();
    let missing = json!({"exists": false, "path": path, "polars_models": 1});

    let outcome = run(&["python", "status", "--json"]);
    assert_eq!((outcome.exit, result(&outcome)), (0, missing.clone()));

    // MG-REQ-0683.2: `install` twice creates once.
    for _ in 0..2 {
        let installed = result(&run(&["python", "install", "--json"]));
        assert_eq!(installed["exists"], true);
        assert_eq!(installed["python_version"], SimPythonInstaller::PYTHON);
        assert_eq!(installed["polars_version"], SimPythonInstaller::POLARS);
        assert!(installed["bytes"].as_i64().unwrap() > 0, "{installed}");
        assert_eq!(result(&run(&["python", "status", "--json"])), installed);
    }
    assert_eq!(python.installs().len(), 1);
    let human = run(&["python", "status"]).stdout;
    for line in [
        "environment: installed",
        &format!("path: {path}"),
        "python: 3.13.0",
        "polars: 2.2.0",
        "models with a Polars step: 1",
    ] {
        assert!(human.lines().any(|found| found == line), "{line}: {human}");
    }

    // MG-REQ-0683.3: `remove` twice deletes the environment and `uv`, and no project file.
    for _ in 0..2 {
        let outcome = run(&["python", "remove", "--json"]);
        assert_eq!((outcome.exit, result(&outcome)), (0, missing.clone()));
        assert!(!files.exists(&managed()).unwrap());
        let uv = Path::new(CACHE_DIR).join("mergus").join("uv");
        assert!(!files.exists(&uv).unwrap());
    }
    let human = run(&["python", "remove"]).stdout;
    assert!(
        human.contains("1 model has a Polars step: the environment is downloaded again"),
        "{human}"
    );
    assert!(files.exists(&Path::new(ROOT).join(POLARS[1].0)).unwrap());
}

#[test]
fn mg_req_0683_5_the_place_with_and_without_a_project() {
    let located = "name = \"sales\"\n[cache]\nlocation = \"kept\"\n";
    let files = project(&[("code/project.toml", located), POLARS[0], POLARS[1]]);
    files.create_dir_all(Path::new("/elsewhere")).unwrap();
    let python = SimPythonInstaller::new(&files);
    let args = ["python", "install", "--json"];

    let version = env!("CARGO_PKG_VERSION");
    let inside = result(&mergus(&files, &python, &args));
    let kept = environments(&Path::new(ROOT).join("kept")).join(version);
    assert_eq!(inside["path"], kept.display().to_string());
    assert_eq!(inside["polars_models"], 1);

    let outside = result(&mergus_in(&files, "/elsewhere", &python, &args));
    assert_eq!(outside["path"], managed().display().to_string());
    assert_eq!(outside["polars_models"], 0);
    assert_eq!(python.installs(), [kept, managed()]);
}
