//! MG-REQ-0636, MG-REQ-0688: the operating system confines the child of a model before it loads
//! its code, and no secret value is in its environment, its arguments or its directory, which is
//! fresh for each model and each run.

use std::path::Path;
use std::thread;
use std::time::Duration;

use mergus_engine_polars::{PolarsError, StepFailure, model_dir};
use mergus_ports::real::{RealClock, RealEnvironment, RealFileSystem, RealPython};
use mergus_ports::{Clock, Environment, FileSystem, Python};
use mergus_sim::SimEnvironment;

use super::{Kept, model, plan, python, python_with, read, scratch, write};

const MODEL: &str = r#"import json, os, sys

def spy(joined):
    before = sorted(os.listdir("."))
    seen = {"env": dict(os.environ), "cwd": os.getcwd(), "argv": sys.argv, "before": before}
    with open("seen.json", "w") as file:
        json.dump(seen, file)
    return joined

def other(joined):
    return spy(joined)
"#;

/// A model that tries what a child may not do, and says how each attempt ended. `{root}` is the
/// project, `{home}` the home of the user, and `{port}` a port of this machine that answers.
const ESCAPES: &str = r#"import json, os, socket, subprocess, sys
import inside

ROOT = {root}

def read(path):
    with open(path) as file:
        return file.read()

def write(path):
    with open(path, "w") as file:
        file.write("x")

def escapes(joined):
    tries = {
        "project": lambda: read(os.path.join(ROOT, "code/project.toml")),
        "state": lambda: read(os.path.join(ROOT, "mergus", "state")),
        "model": lambda: write(os.path.join(ROOT, "code/models", "model.py")),
        "lib": lambda: write(os.path.join(ROOT, "code/lib", "inside.py")),
        "beside": lambda: write(os.path.join(os.path.dirname(os.getcwd()), "beside")),
        "home": lambda: os.listdir({home}),
        "network": lambda: socket.create_connection(("127.0.0.1", {port}), 5),
        "process": lambda: subprocess.run([sys.executable, "-c", ""], check=True),
        "own": lambda: write("own"),
    }
    ended = {}
    for name, attempt in tries.items():
        try:
            attempt()
            ended[name] = "done"
        except OSError as error:
            ended[name] = "OSError"
    raise RuntimeError(json.dumps(ended))

def reads_the_project(joined):
    read(os.path.join(ROOT, "code/project.toml"))
"#;

const SECRET: &str = "s3cr3t-value-0688";

/// The variables the child may see (MG-REQ-0006).
const ALLOWED: [&str; 13] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "TZ",
    "SYSTEMROOT",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_ARCHITEW6432",
    "VIRTUAL_ENV",
    "PYTHONHASHSEED",
    "PYTHONNOUSERSITE",
    "TMP",
    "TEMP",
    "TMPDIR",
];

/// The variables the child sets itself once it runs: Python under the C locale (PEP 538), and
/// `polars` when it is imported, for its allocator.
const SET_BY_THE_CHILD: [&str; 2] = ["LC_CTYPE", "_RJEM_MALLOC_CONF"];

/// What the step saw, read from its working directory.
#[cfg(test)]
fn seen(dir: &Path) -> serde_json::Value {
    serde_json::from_str(&read(&dir.join("seen.json"))).unwrap()
}

/// Fails when the environment, the arguments or the files of a child, whose directory was
/// `current` and is now `dir`, hold the secret, or when the environment has a variable outside
/// the allowlist.
#[cfg(test)]
fn no_secret_reaches_python(seen: &serde_json::Value, current: &Path, dir: &Path) {
    for (name, value) in seen["env"].as_object().unwrap() {
        let mut allowed =
            ALLOWED.contains(&name.as_str()) || SET_BY_THE_CHILD.contains(&name.as_str());
        // On macOS, the child's own CoreFoundation runtime adds this variable at startup.
        if cfg!(target_os = "macos") {
            allowed |= name == "__CF_USER_TEXT_ENCODING";
        }
        // On Windows, the system gives every AppContainer the places of its own folder.
        if cfg!(windows) {
            allowed |= ["LOCALAPPDATA", "APPDATA", "USERPROFILE"].contains(&name.as_str());
        }
        assert!(allowed, "{name} reached Python");
        assert!(
            !value.as_str().unwrap().contains(SECRET),
            "{name} holds the secret"
        );
    }
    // Its temporary files are in its own directory (MG-REQ-0679.4).
    for name in ["TMP", "TEMP", "TMPDIR"] {
        assert_eq!(seen["env"][name], current.display().to_string());
    }
    assert!(!seen["argv"].to_string().contains(SECRET));
    for file in RealFileSystem.list_dir(dir).unwrap() {
        if let Ok(bytes) = RealFileSystem.read(&file) {
            let text = String::from_utf8_lossy(&bytes);
            assert!(!text.contains(SECRET), "{}", file.display());
        }
    }
}

/// Every variable of this process that `mergus_security::python_command` passes, as a run
/// gives them (`SYSTEMROOT` and the processor are needed on Windows), and secret values in
/// variables that hold credentials.
#[cfg(test)]
fn with_secrets() -> SimEnvironment {
    let mut vars: Vec<(String, String)> = ALLOWED[..8]
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), RealEnvironment.var(name)?)))
        .collect();
    for name in ["WAREHOUSE_TOKEN", "AWS_SECRET_ACCESS_KEY", "PGPASSWORD"] {
        vars.push((name.to_owned(), SECRET.to_owned()));
    }
    SimEnvironment::new(vars, None)
}

#[test]
fn mg_req_0636_server_mode_isolates_python() {
    let root = scratch("isolation");
    write(&root.join("code/models").join("model.py"), MODEL);
    let environment = with_secrets();
    let first_run = root.join("run-1");
    let Some(python) = python_with(&root, &first_run, &environment) else {
        return;
    };
    let files = Kept::new(&root);
    let second_run = root.join("run-2");
    // Twice in one run, another model, and another run.
    for (run, name, step) in [
        (&first_run, "sales", "spy"),
        (&first_run, "sales", "spy"),
        (&first_run, "returns", "other"),
        (&second_run, "sales", "spy"),
    ] {
        let current = model_dir(run, name).unwrap();
        plan(&python, &files, &model(&root, name, "model", step), run).unwrap();
        assert!(!RealFileSystem.exists(&current).unwrap());
        let seen = seen(&files.last());
        no_secret_reaches_python(&seen, &current, &files.last());
        assert_eq!(seen["cwd"], current.display().to_string());
        assert_eq!(seen["before"], serde_json::json!(["lib", "model.py"]));
    }
}

/// A server of this machine, which is not confined. It writes its port, and answers until the
/// file `stop` exists.
const SERVER: &str = r#"import os, socket, time
server = socket.create_server(("127.0.0.1", 0))
server.settimeout(0.05)
with open("port.tmp", "w") as file:
    file.write(str(server.getsockname()[1]))
os.replace("port.tmp", "port")
end = time.monotonic() + 100
while not os.path.exists("stop") and time.monotonic() < end:
    try:
        server.accept()[0].close()
    except TimeoutError:
        pass
"#;

/// Calls `test` with the port of a [`SERVER`] that answers meanwhile.
#[cfg(test)]
fn with_server(python: &RealPython, dir: &Path, test: impl FnOnce(&str)) {
    /// Stops the server, also when the test fails.
    struct Stop<'a>(&'a Path);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            let _ignored = RealFileSystem.write(&self.0.join("stop"), b"");
        }
    }
    RealFileSystem.create_dir_all(dir).unwrap();
    thread::scope(|scope| {
        let server = scope.spawn(|| python.run(SERVER, &[], dir).unwrap());
        let stop = Stop(dir);
        let clock = RealClock::new();
        while !RealFileSystem.exists(&dir.join("port")).unwrap() && !server.is_finished() {
            clock.sleep(Duration::from_millis(5));
        }
        test(&read(&dir.join("port")));
        drop(stop);
        assert_eq!(server.join().unwrap().code, Some(0));
    });
}

#[test]
fn mg_req_0688_python_child_confined() {
    let root = scratch("confined");
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    with_server(&python, &root.join("server"), |port| {
        the_child_is_confined(&python, &root, &work, port);
    });
}

/// A child tries what it may not do, a connection to `port` too, and each attempt is the
/// error of the operating system.
#[cfg(test)]
fn the_child_is_confined(python: &RealPython, root: &Path, work: &Path, port: &str) {
    let home = ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|name| RealEnvironment.var(name))
        .unwrap();
    let text = |path: &Path| serde_json::to_string(&path.display().to_string()).unwrap();
    let source = ESCAPES
        .replace("{root}", &text(root))
        .replace("{home}", &text(Path::new(&home)))
        .replace("{port}", port);
    write(&root.join("code/models").join("model.py"), &source);
    write(&root.join("code/lib").join("inside.py"), "");
    write(&root.join("code/project.toml"), "name = \"shop\"\n");
    write(&root.join("mergus").join("state"), "state");
    let escapes = model(root, "sales", "model", "escapes");
    let error = plan(python, &RealFileSystem, &escapes, work).unwrap_err();
    let PolarsError::StepFailed {
        failure: StepFailure::Exception { message, .. },
        ..
    } = &error
    else {
        panic!("{error:?}");
    };
    let ended: serde_json::Value = serde_json::from_str(message).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "project": "OSError", "state": "OSError", "model": "OSError", "lib": "OSError",
            "beside": "OSError", "home": "OSError", "network": "OSError", "process": "OSError",
            "own": "done",
        })
    );
    assert_eq!(read(&root.join("code/models").join("model.py")), source);

    // A denied action the step does not catch is the error of the step (MG-REQ-0688.6).
    let reads = model(root, "sales", "model", "reads_the_project");
    let error = plan(python, &RealFileSystem, &reads, work).unwrap_err();
    assert_eq!(error.code(), Some("MG-0627"));
    assert!(error.to_string().contains("PermissionError"), "{error}");
}

/// A link of `lib` that leaves it would give the child a file it may not read: it has no copy.
#[cfg(unix)]
#[test]
fn mg_req_0688_a_link_out_of_lib_is_not_copied() {
    let root = scratch("links");
    write(
        &root.join("code/models").join("model.py"),
        "import inner\n\ndef step(joined):\n    return joined\n\ndef leaves(joined):\n    import outer\n",
    );
    write(&root.join("outside.py"), "");
    let lib = root.join("code/lib");
    write(&lib.join("real.py"), "");
    std::os::unix::fs::symlink("real.py", lib.join("inner.py")).unwrap();
    std::os::unix::fs::symlink("../outside.py", lib.join("outer.py")).unwrap();
    std::os::unix::fs::symlink("nothing", lib.join("broken.py")).unwrap();
    std::os::unix::fs::symlink(".", lib.join("cycle")).unwrap();
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let step = model(&root, "sales", "model", "step");
    plan(&python, &RealFileSystem, &step, &work).unwrap();
    let leaves = model(&root, "sales", "model", "leaves");
    let error = plan(&python, &RealFileSystem, &leaves, &work).unwrap_err();
    assert!(error.to_string().contains("ModuleNotFoundError"), "{error}");
}
