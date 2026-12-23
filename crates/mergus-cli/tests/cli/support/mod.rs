//! What the tests of `mergus run` on real DuckDB files share: a project whose raw and ops are
//! local DuckLake catalogs, and the real binary that runs it.

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{
    Database, DatabaseLocation, Environment, Extension, FileSystem, PortError, Process,
    ProcessCommand, Random,
};
use serde_json::Value;

/// `project.toml`: raw and ops in local DuckLake catalogs, whose catalog files are in
/// `outside`, and the seed `codes`. Each catalog is a TOML literal string, so the
/// backslashes of a Windows path are not escapes.
#[cfg(test)]
fn project(outside: &Path) -> String {
    let catalog = |zone: &str| {
        outside
            .join(format!("{zone}.ducklake"))
            .display()
            .to_string()
    };
    format!(
        "name = \"sales\"\n\n[raw]\nprofile = \"local\"\nlocation = \"lake/raw\"\n\
         catalog = '{}'\n\n[ops]\nprofile = \"local\"\nlocation = \"lake/ops\"\n\
         catalog = '{}'\n\n[seeds.codes]\ncolumns = {{ id = \"BIGINT\" }}\n",
        catalog("raw"),
        catalog("ops")
    )
}

/// A new project of `project.toml` and the seed `codes`, in a new directory for the test
/// `name`; its catalogs are outside it.
#[cfg(test)]
pub fn new_project(name: &str) -> PathBuf {
    let dir = scratch(name);
    let root = dir.join("project");
    let catalogs = dir.join("catalogs");
    RealFileSystem.create_dir_all(&catalogs).unwrap();
    write(&root.join("project.toml"), &project(&catalogs));
    write(&root.join("seeds").join("codes.csv"), CODES);
    root
}

/// The rows of the seed `codes`.
const CODES: &str = "id\n7\n8\n";

/// A new, empty directory for the test `name`, under the target directory of the tests.
#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-cli-{name}-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
pub fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// Whether the DuckDB extensions `mergus run` loads for raw, `ducklake` and `httpfs`, are in
/// its cache or can be downloaded. `false` skips the test, unless `CI` is set: then it fails.
#[cfg(test)]
pub fn has_extensions() -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!ci, "no user cache directory in CI");
        return false;
    };
    let database = RealDatabase::new(&cache_dir);
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    for extension in [Extension::DuckLake, Extension::Httpfs] {
        match session.load_extension(extension) {
            Ok(()) => {}
            Err(PortError::ExtensionUnavailable { .. }) if !ci => return false,
            Err(error) => panic!("the DuckDB extension `{}`: {error}", extension.name()),
        }
    }
    true
}

/// The events `mergus run --json` with `args` printed in `root`, its exit code and its
/// standard error.
#[cfg(test)]
pub fn run(root: &Path, args: &[&str]) -> (Vec<Value>, Option<i32>, String) {
    let mut all = vec!["run", "--json"];
    all.extend(args);
    mergus(root, &all)
}

/// The events the command `args`, given `--json`, printed in `root`, its exit code and its
/// standard error.
#[cfg(test)]
pub fn mergus(root: &Path, args: &[&str]) -> (Vec<Value>, Option<i32>, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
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

/// The text of each cell of the rows of `preview`, the result of `mergus preview --json`;
/// `None` for a `NULL`.
#[cfg(test)]
pub fn texts(preview: &Value) -> Vec<Vec<Option<String>>> {
    let rows = preview["untrusted_rows"].as_array().unwrap().iter();
    let cells = |row: &Value| {
        let cells = row.as_array().unwrap().iter();
        cells
            .map(|cell| {
                cell.get("text")
                    .map(|text| text.as_str().unwrap().to_owned())
            })
            .collect()
    };
    rows.map(cells).collect()
}
