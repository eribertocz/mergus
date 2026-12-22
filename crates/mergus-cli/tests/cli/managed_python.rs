//! MG-REQ-0681: the Polars steps of a run execute in the environment Mergus creates, with the
//! real binary and the real downloads of `uv`, Python and `polars`. The machine offers a
//! Python in the project's `.venv` and one on the search path, and neither is started. The test
//! skips when a host cannot be reached and `CI` is unset; in CI it fails instead.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{Environment, FileSystem, Process, ProcessCommand, Random};
use serde_json::Value;

/// The cache is in the project, so the test leaves nothing in the user's own.
const PROJECT: &str = "name = \"sales\"\n[cache]\nlocation = \"cache\"\n";

const MODEL: &str = "import polars as pl\n\n\ndef orders():\n    \
                     return pl.LazyFrame({\"id\": [1, 2]})\n";

fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// A new project whose `.venv` and `bin` hold a Python that writes `started` when it runs.
fn project() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-cli-managed-{:016x}",
        RealRandom::new().next_u64()
    ));
    write(&root.join("project.toml"), PROJECT);
    write(&root.join("models").join("orders.py"), MODEL);
    let started = root.join("started").display().to_string();
    for python in [".venv/bin/python", "bin/python3", "bin/python"] {
        let path = root.join(python);
        write(&path, &format!("#!/bin/sh\necho {python} >> '{started}'\n"));
        executable(&path);
    }
    root
}

/// Lets the file at `path` be run; Windows runs no shell script, and starts neither.
fn executable(path: &Path) {
    if cfg!(unix) {
        let command = ProcessCommand {
            program: "/bin/chmod".to_owned(),
            args: vec!["755".to_owned(), path.display().to_string()],
            current_dir: None,
            env: Vec::new(),
            clear_env: false,
        };
        assert_eq!(RealProcess.run(&command).unwrap().code, Some(0));
    }
}

/// The events and the exit code of `mergus <args> --json` in `root`, with `variables` set.
fn mergus(root: &Path, args: &[&str], variables: &[(&str, &str)]) -> (Vec<Value>, Option<i32>) {
    let mut env = vec![("PATH".to_owned(), root.join("bin").display().to_string())];
    env.extend(
        variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args
            .iter()
            .chain(&["--json"])
            .map(|arg| (*arg).to_owned())
            .collect(),
        current_dir: Some(root.to_path_buf()),
        env,
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let events = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (events, output.code)
}

/// As [`mergus`] for `run`. Python leaves `__pycache__` next to the model, which every later
/// command would refuse as a folder of models (MG-0302), so it is removed.
fn run(root: &Path, variables: &[(&str, &str)]) -> (Vec<Value>, Option<i32>) {
    let ended = mergus(root, &["run"], variables);
    let bytecode = root.join("models").join("__pycache__");
    if RealFileSystem.exists(&bytecode).unwrap() {
        RealFileSystem.remove_dir_all(&bytecode).unwrap();
    }
    ended
}

/// The event of type `kind` of `events`.
fn event<'a>(events: &'a [Value], kind: &str) -> &'a Value {
    events
        .iter()
        .find(|event| event["type"] == kind)
        .unwrap_or_else(|| panic!("no {kind}: {events:?}"))
}

/// Whether `events` say that a host could not be reached, or that the proxy of this machine
/// refuses it, which skips the test unless `CI` is set. Another answer, such as 404, is a wrong
/// record and never skips it.
fn offline(events: &[Value]) -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    !ci && events.iter().any(|event| {
        let message = event["message"].as_str().unwrap_or_default();
        event["code"] == "MG-0642"
            && message.contains("could not be reached")
            && (!message.contains("it answered")
                || message.contains("it answered 403")
                || message.contains("it answered 407"))
    })
}

#[test]
fn mg_req_0681_polars_runs_in_managed_environment() {
    let root = project();
    let (events, code) = run(&root, &[]);
    if offline(&events) {
        return;
    }
    assert_eq!(code, Some(0), "{events:?}");
    let finished = event(&events, "step_finished");
    assert_eq!(finished["rows"], 2, "{finished}");
    assert!(!RealFileSystem.exists(&root.join("started")).unwrap());

    // The environment is under the cache, with the recorded versions.
    let (events, _) = mergus(&root, &["python", "status"], &[]);
    let python = &event(&events, "run_finished")["result"]["python"];
    assert_eq!(python["exists"], true, "{python}");
    assert_eq!(python["polars_version"], "2.2.0", "{python}");
    let path = root
        .join("cache")
        .join("python")
        .join(env!("CARGO_PKG_VERSION"));
    assert_eq!(python["path"], path.display().to_string());

    // MG-REQ-0681.4: it is used with no network.
    let nowhere = "http://127.0.0.1:9";
    let proxies = [("HTTPS_PROXY", nowhere), ("HTTP_PROXY", nowhere)];
    write(
        &root.join("models").join("orders.py"),
        &MODEL.replace("[1, 2]", "[1, 2, 3]"),
    );
    let (events, code) = run(&root, &proxies);
    assert_eq!(code, Some(0), "{events:?}");
    assert_eq!(event(&events, "step_finished")["rows"], 3, "{events:?}");

    let (events, code) = mergus(&root, &["python", "remove"], &proxies);
    assert_eq!(code, Some(0), "{events:?}");
    assert!(!RealFileSystem.exists(&path).unwrap());
    RealFileSystem.remove_dir_all(&root).unwrap();
}
