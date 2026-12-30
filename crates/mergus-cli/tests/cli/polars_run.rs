//! MG-REQ-0704: `mergus run` executes the Polars steps of a `.py` model, with the real
//! binary, the real Python child and `polars`. The test skips when no interpreter with
//! `polars` is found and `CI` is unset; in CI it fails instead.

use std::path::{Path, PathBuf};

use crate::support::work_of;
use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess, RealPython};
use mergus_ports::{Environment, FileSystem, Process, ProcessCommand, Python};
use serde_json::Value;

const PROJECT: &str = "name = \"sales\"\n";

const STG: &str = "SELECT 10.0::DOUBLE AS amount UNION ALL SELECT 2.5::DOUBLE AS amount";

/// A `.py` model of two Polars steps: `rated` reads the model `stg_sales`, and `sales_usd`,
/// the model's result, reads the step `rated`. `unused` is read by no step of the result.
const MODEL: &str = r#"import polars as pl


def rated(stg_sales):
    return stg_sales.with_columns(pl.lit(2.0).alias("rate"))


def unused(stg_sales):
    if stg_sales is not None:
        raise RuntimeError("a step the result does not read never runs")
    return stg_sales.with_columns(pl.lit(0.0).alias("never"))


def sales_usd(rated):
    return rated.with_columns((pl.col("amount") * pl.col("rate")).alias("amount_usd"))
"#;

/// A new, empty directory for the test `name`, under the target directory of the tests.
#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("mergus-cli-{name}"))
}

#[cfg(test)]
fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// The path of the Python found from `root` that imports `polars`. `None` skips the test,
/// unless `CI` is set: then it fails.
#[cfg(test)]
pub(crate) fn polars_python(root: &Path) -> Option<String> {
    let env = mergus_security::python_command(
        "python3",
        &[],
        &root.display().to_string(),
        &RealEnvironment,
    )
    .env;
    let ci = RealEnvironment.var("CI").is_some();
    let python = match RealPython::locate(None, root, env) {
        Ok(python) => python,
        Err(_) if !ci => return None,
        Err(error) => panic!("no Python interpreter in CI: {error}"),
    };
    let check = python
        .run(
            "import site, sys\nsite.main()\nimport polars\nprint(sys.executable)\n",
            &[],
            root,
        )
        .unwrap();
    match check.code {
        Some(0) => {
            mergus_sim::allow_confined(&python, root).unwrap();
            Some(String::from_utf8(check.stdout).unwrap().trim().to_owned())
        }
        _ if !ci => None,
        _ => panic!(
            "the Python of CI cannot import polars: {}",
            String::from_utf8_lossy(&check.stderr)
        ),
    }
}

/// The events `mergus run --json` printed in `root`, and its exit code.
#[cfg(test)]
fn run(root: &Path) -> (Vec<Value>, Option<i32>, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: vec!["run".to_owned(), "--json".to_owned()],
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let events = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (events, output.code, stderr)
}

#[test]
fn mg_req_0704_polars_step_executes_in_run() {
    let root = scratch("polars-run");
    write(&root.join("code/project.toml"), PROJECT);
    write(&root.join("code/models").join("stg_sales.sql"), STG);
    write(&root.join("code/models").join("sales_usd.py"), MODEL);
    let Some(interpreter) = polars_python(&root) else {
        return;
    };
    // The managed environment is a download: the run uses the Python that was found.
    write(
        &root.join("code/project.toml"),
        &format!("{PROJECT}[python]\ninterpreter = '{interpreter}'\n"),
    );
    let (events, code, stderr) = run(&root);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");

    let of = |kind: &str| -> Vec<&Value> {
        events
            .iter()
            .filter(|event| event["type"] == kind)
            .collect()
    };
    let started = of("step_started");
    let polars: Vec<&&Value> = started
        .iter()
        .filter(|event| event["engine"] == "polars")
        .collect();
    assert_eq!(polars.len(), 1, "{events:?}");
    assert_eq!(polars[0]["model"], "sales_usd");
    let finished = of("step_finished")
        .into_iter()
        .find(|event| event["model"] == "sales_usd")
        .unwrap();
    assert_eq!(finished["step_id"], polars[0]["step_id"]);
    assert_eq!(finished["status"], "succeeded", "{finished}");
    assert_eq!(finished["rows"], 2, "{finished}");
    let id = finished["step_id"].as_str().unwrap();
    let result = work_of(&root)
        .join("candidates")
        .join(id)
        .join("result.arrow");
    let size = RealFileSystem.read(&result).unwrap().len();
    assert_eq!(finished["bytes"], size, "{finished}");

    work_zone(&root);
}

/// `numbered` needs no column of `stg_sales`, only its rows; the result has a row only when none
/// of them was lost, repeated or moved.
const COUNTING: &str = r#"import polars as pl


def numbered(stg_sales):
    return stg_sales.with_row_index("i").select(pl.col("i").cast(pl.Int64))


def counted(numbered):
    seen = numbered.select(pl.len().alias("n"), pl.col("i").sum().alias("sum"),
                           pl.col("i").n_unique().alias("distinct"))
    return seen.filter(pl.col("n") == 200_000, pl.col("sum") == 19_999_900_000,
                       pl.col("distinct") == 200_000)
"#;

#[test]
fn mg_req_0679_a_run_counts_rows_no_column_of_which_is_read() {
    let root = scratch("polars-counting");
    write(&root.join("code/project.toml"), PROJECT);
    write(
        &root.join("code/models").join("stg_sales.sql"),
        "SELECT range AS id, range * 2 AS amount FROM range(200000)",
    );
    write(&root.join("code/models").join("counted.py"), COUNTING);
    let Some(interpreter) = polars_python(&root) else {
        return;
    };
    write(
        &root.join("code/project.toml"),
        &format!("{PROJECT}[python]\ninterpreter = '{interpreter}'\n"),
    );
    let (events, code, stderr) = run(&root);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let rows: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "step_finished" && event["model"] == "counted")
        .map(|event| &event["rows"])
        .collect();
    assert_eq!(rows, [1], "{events:?}");
}

/// The candidate of every step of the run in `root` is complete; nothing is left in scratch.
#[cfg(test)]
fn work_zone(root: &Path) {
    let candidates = work_of(root).join("candidates");
    let complete = RealFileSystem
        .list_dir(&candidates)
        .unwrap()
        .iter()
        .filter(|entry| RealFileSystem.exists(&entry.join("complete.json")).unwrap())
        .count();
    assert_eq!(complete, 2);
    let runs = work_of(root).join("runs");
    assert!(RealFileSystem.list_dir(&runs).unwrap().is_empty());
}

/// A step that sets its own limits, priority and processors, as any program may, and cannot
/// set those of the process that started it, nor signal it. The sandbox of macOS refuses the
/// priority of the step itself too.
const ON_PROCESSES: &str = r#"import os
import sys

import polars as pl


def _refused(call, *arguments):
    try:
        call(*arguments)
    except OSError:
        return True
    return False


def _set_own_priority(process, nice):
    try:
        os.setpriority(os.PRIO_PROCESS, process, nice)
    except PermissionError:
        if sys.platform != "darwin":
            raise


def steps(stg_sales):
    parent = os.getppid()
    seen = []
    if hasattr(os, "setpriority"):
        nice = os.getpriority(os.PRIO_PROCESS, 0)
        _set_own_priority(0, nice)
        _set_own_priority(os.getpid(), nice)
        seen.append(_refused(os.setpriority, os.PRIO_PROCESS, parent, nice))
        seen.append(_refused(os.kill, parent, 0))
    if hasattr(os, "sched_setaffinity"):
        import resource

        processors = os.sched_getaffinity(0)
        os.sched_setaffinity(0, processors)
        seen.append(_refused(os.sched_setaffinity, parent, processors))
        limits = resource.getrlimit(resource.RLIMIT_CORE)
        resource.setrlimit(resource.RLIMIT_CORE, limits)
        resource.prlimit(os.getpid(), resource.RLIMIT_CORE, limits)
        seen.append(_refused(resource.prlimit, parent, resource.RLIMIT_CORE, limits))
    if not all(seen):
        raise RuntimeError(f"the step changed another process: {seen}")
    return stg_sales.with_columns(pl.lit(1.0).alias("rate"))
"#;

#[test]
fn mg_req_0688_9_a_step_changes_no_other_process() {
    let root = scratch("polars-processes");
    write(&root.join("code/models").join("stg_sales.sql"), STG);
    write(&root.join("code/models").join("steps.py"), ON_PROCESSES);
    let Some(interpreter) = polars_python(&root) else {
        return;
    };
    write(
        &root.join("code/project.toml"),
        &format!("{PROJECT}[python]\ninterpreter = '{interpreter}'\n"),
    );
    let (events, code, stderr) = run(&root);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
}
