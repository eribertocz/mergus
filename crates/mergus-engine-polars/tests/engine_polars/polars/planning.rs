//! MG-REQ-0679: each step is called once with empty LazyFrames for the plan of the model, and
//! once with its inputs for its result; its failures are typed and name the project's files.

use std::path::Path;

use mergus_engine_polars::{Model, PolarsError, StepFailure, child_environment};
use mergus_ports::real::{RealEnvironment, RealFileSystem, RealPython};
use mergus_ports::{FileSystem, Python};

use super::{Table, column, execute, floats, model, plan, python, scratch, write};

const MODEL: &str = r#"import polars as pl
from helpers import usd

def in_usd(*, joined):
    return joined.with_columns(usd(pl.col("amount"), pl.col("rate")).alias("amount_usd"))

def seen(joined):
    import this
    raise ValueError(f"{this.SOURCE} {joined.collect().height}")

def fails(joined):
    raise ValueError("no rate for 2026-01-01")

def not_lazy(joined):
    return "SELECT 1"

def bad_column(joined):
    return joined.select(pl.col("no_such_column"))

def misses(joined):
    with open(__file__.replace("model.py", "none.csv")) as file:
        return file

def deep(joined):
    import this
    return this.fails()
"#;

/// `this` is also a module of the standard library: the project's `lib` comes first.
const THIS: &str = r#"SOURCE = "lib"

def fails():
    import traceback
    raise ValueError("|".join(frame.filename for frame in traceback.extract_stack()[-2:]))
"#;

/// The project of [`MODEL`] in a new directory, and its interpreter.
#[cfg(test)]
fn project(name: &str) -> Option<(std::path::PathBuf, std::path::PathBuf, RealPython)> {
    let root = scratch(name);
    write(&root.join("code/models").join("model.py"), MODEL);
    let lib = root.join("code/lib");
    write(
        &lib.join("helpers.py"),
        "def usd(a, r):\n    return a * r\n",
    );
    write(&lib.join("this.py"), THIS);
    let work = root.join("work");
    let python = python(&root, &work)?;
    Some((root, work, python))
}

/// The type and the message of the exception of `error`, which is `MG-0627`.
#[cfg(test)]
fn raised(error: PolarsError) -> (String, String) {
    assert_eq!(error.code(), Some("MG-0627"), "{error:?}");
    match error {
        PolarsError::StepFailed {
            failure: StepFailure::Exception { kind, message },
            ..
        } => (kind, message),
        other => panic!("{other:?}"),
    }
}

#[test]
fn mg_req_0679_a_plan_calls_the_steps_with_empty_frames() {
    let Some((root, work, python)) = project("planning") else {
        return;
    };
    let in_usd = model(&root, "sales", "model", "in_usd");
    let planned = plan(&python, &RealFileSystem, &in_usd, &work).unwrap();
    assert_eq!(*planned.schema, *floats(&["amount", "rate", "amount_usd"]));
    let joined = Table::joined();
    let inputs = [("joined", &joined)];
    let output = execute(&python, &RealFileSystem, &in_usd, &inputs, &work).unwrap();
    assert_eq!(output.schema.unwrap(), planned.schema);
    assert_eq!(column(&output.batches, "amount_usd"), [20.0, 1.0]);

    // What a step computes itself sees no row in a plan, and every row in a run.
    let seen = model(&root, "sales", "model", "seen");
    let error = plan(&python, &RealFileSystem, &seen, &work).unwrap_err();
    assert_eq!(raised(error).1, "lib 0");
    let error = execute(&python, &RealFileSystem, &seen, &inputs, &work).unwrap_err();
    assert_eq!(raised(error).1, "lib 2");
}

#[test]
fn mg_req_0679_failures_are_typed() {
    let Some((root, work, python)) = project("failures") else {
        return;
    };
    failures_of_a_step(&python, &root, &work);
    failures_name_the_files_of_the_project(&python, &root, &work);
    failures_of_the_file(&python, &root, &work);
    missing_polars(&python, &root, &work);
}

/// An exception in the call, a return value that is not a LazyFrame, and an exception while
/// the result is computed are `MG-0627`.
#[cfg(test)]
fn failures_of_a_step(python: &RealPython, root: &Path, work: &Path) {
    let joined = Table::joined();
    let inputs = [("joined", &joined)];
    let fails = model(root, "sales", "model", "fails");
    let error = plan(python, &RealFileSystem, &fails, work).unwrap_err();
    assert_eq!(
        error.to_string(),
        "model `sales`, step `fails`: ValueError: no rate for 2026-01-01"
    );
    assert_eq!(raised(error).0, "ValueError");
    let not_lazy = model(root, "sales", "model", "not_lazy");
    let error = execute(python, &RealFileSystem, &not_lazy, &inputs, work).unwrap_err();
    assert_eq!(error.code(), Some("MG-0627"));
    assert!(
        matches!(
            &error,
            PolarsError::StepFailed { step, failure: StepFailure::NotLazyFrame { returned }, .. }
                if returned == "str" && step == "not_lazy"
        ),
        "{error:?}"
    );
    let bad_column = model(root, "sales", "model", "bad_column");
    let error = execute(python, &RealFileSystem, &bad_column, &inputs, work).unwrap_err();
    assert_eq!(raised(error).0, "ColumnNotFoundError");
}

/// The child reads copies: what an error or a traceback names is the file of the project.
#[cfg(test)]
fn failures_name_the_files_of_the_project(python: &RealPython, root: &Path, work: &Path) {
    let misses = model(root, "sales", "model", "misses");
    let (kind, message) = raised(plan(python, &RealFileSystem, &misses, work).unwrap_err());
    // The project cannot be read: neither can what is not there.
    assert!(
        ["PermissionError", "FileNotFoundError"].contains(&kind.as_str()),
        "{kind}: {message}"
    );
    let deep = model(root, "sales", "model", "deep");
    let (_, message) = raised(plan(python, &RealFileSystem, &deep, work).unwrap_err());
    let this = root.join("code/lib").join("this.py");
    let named: Vec<&str> = message.split('|').collect();
    assert_eq!(
        named,
        [
            deep.module.display().to_string(),
            this.display().to_string()
        ]
    );
}

/// A model file that raises when imported, or that lacks the function of a step, did not load:
/// `MG-0628`, naming the model and the file.
#[cfg(test)]
fn failures_of_the_file(python: &RealPython, root: &Path, work: &Path) {
    let missing = model(root, "sales", "model", "no_such_step");
    let error = plan(python, &RealFileSystem, &missing, work).unwrap_err();
    assert_eq!(error.code(), Some("MG-0628"));
    assert!(
        matches!(&error, PolarsError::LoadFailed { model, file, kind, .. }
            if model == "sales" && *file == missing.module.display().to_string()
                && kind == "AttributeError"),
        "{error:?}"
    );
    write(
        &root.join("code/models").join("broken.py"),
        "import polars as pl\nraise RuntimeError('broken at import')\n",
    );
    let broken: Model = model(root, "broken", "broken", "broken");
    let error = plan(python, &RealFileSystem, &broken, work).unwrap_err();
    assert_eq!(error.code(), Some("MG-0628"));
    assert!(
        matches!(&error, PolarsError::LoadFailed { kind, message, .. }
            if kind == "RuntimeError" && message == "broken at import"),
        "{error:?}"
    );
    assert!(error.to_string().contains("fix the file"));
}

/// A child that cannot import `polars` is `MG-0629`, with its fix. Any exception the import
/// raises counts, with its own type. The interpreter is one of an environment of its own,
/// whose `polars` is a file that raises.
#[cfg(test)]
fn missing_polars(python: &RealPython, root: &Path, work: &Path) {
    const CREATE: &str = "import os, sysconfig, venv\nvenv.create('empty', with_pip=False)\n\
        home = os.path.abspath('empty')\n\
        names = {'base': home, 'platbase': home}\n\
        print(sysconfig.get_path('purelib', 'venv', names), end='')\n";
    let created = python.run(CREATE, &[], root).unwrap();
    assert_eq!(created.code, Some(0), "{created:?}");
    let polars = Path::new(&String::from_utf8(created.stdout).unwrap()).join("polars.py");
    let interpreter = if cfg!(windows) {
        "empty/Scripts/python.exe"
    } else {
        "empty/bin/python"
    };
    let env = child_environment(&work.display().to_string(), &RealEnvironment);
    let empty = RealPython::locate(Some(&root.join(interpreter)), root, env).unwrap();
    mergus_sim::allow_confined(&empty, root).unwrap();
    let in_usd = model(root, "sales", "model", "in_usd");
    // A file of `lib` named like it does not stand in for the one of the interpreter.
    write(&root.join("code/lib").join("polars.py"), "");
    for (kind, message) in [
        ("ImportError", "no polars here"),
        ("RuntimeError", "broken"),
    ] {
        write(&polars, &format!("raise {kind}('{message}')\n"));
        let error = plan(&empty, &RealFileSystem, &in_usd, work).unwrap_err();
        assert_eq!(error.code(), Some("MG-0629"));
        assert!(
            matches!(&error, PolarsError::PolarsMissing { kind: found, message: text, .. }
                if found == kind && text == message),
            "{error:?}"
        );
        assert!(error.to_string().contains("run `mergus python install`"));
    }
}

/// A folder `__pycache__` under `models` would be refused by the next command as a folder of
/// models with a wrong name (MG-0302).
#[test]
fn mg_req_0679_reading_a_model_writes_nothing_in_the_project() {
    let Some((root, work, python)) = project("bytecode") else {
        return;
    };
    let in_usd = model(&root, "sales", "model", "in_usd");
    plan(&python, &RealFileSystem, &in_usd, &work).unwrap();
    for folder in ["models", "lib"] {
        let cache = root.join(folder).join("__pycache__");
        assert!(!RealFileSystem.exists(&cache).unwrap(), "{folder}");
    }
}
