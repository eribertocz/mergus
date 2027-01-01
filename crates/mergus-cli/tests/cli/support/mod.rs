//! What the tests of `mergus run` on real DuckDB files share: a project with its store in
//! SQLite, and the real binary that runs it.

use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::store_catalog;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, Environment, Extension,
    FileSystem, PortError, Process, ProcessCommand, quote_literal, sql,
};
use mergus_project::{read_configuration, work_folder};
use mergus_sim::WrittenModel;
use serde_json::Value;

/// `code/project.toml`: a store in its default place, and the seed `codes`.
const PROJECT: &str = "name = \"sales\"\n\n[seeds.codes]\ncolumns = { id = \"BIGINT\" }\n";

/// A new project of `code/project.toml` and the seed `codes`, in a new directory for the test `name`.
#[cfg(test)]
pub fn new_project(name: &str) -> PathBuf {
    let root = scratch(name).join("project");
    write(&root.join("code/project.toml"), PROJECT);
    write(&root.join("code/seeds").join("codes.csv"), CODES);
    root
}

/// Writes the files of `models` in the project at `root`.
#[cfg(test)]
pub fn declare(root: &Path, models: &[WrittenModel]) {
    for (path, text) in models.iter().flat_map(WrittenModel::files) {
        write(&root.join(path), &text);
    }
}

/// The operations of the project at `root`, opened to read them, attached as `operations`.
#[cfg(test)]
pub fn operations_of(root: &Path) -> Box<dyn DatabaseConnection> {
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection.load_extension(Extension::Sqlite).unwrap();
    let file = root.join("mergus/operations/operations.sqlite");
    let attach = sql!(
        "ATTACH {file} AS operations (TYPE sqlite)",
        file = quote_literal(&file.display().to_string())
    );
    connection.execute(&attach, &[]).unwrap();
    connection
}

/// Where the project at `root` keeps what it published.
#[cfg(test)]
pub fn published_in(root: &Path) -> PathBuf {
    root.join("mergus").join("published")
}

/// A session with the store of the project at `root`, and the name it is attached as.
#[cfg(test)]
pub fn store_of(root: &Path) -> (Box<dyn DatabaseConnection>, String) {
    let configuration = read_configuration(&RealFileSystem, root).unwrap();
    let store = store_catalog(&configuration.warehouse(root), None).unwrap();
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    session
        .attach_ducklake(&store, &DuckLakeAccess::default())
        .unwrap();
    (session, store.alias)
}

/// The folder of the work of the project at `root`.
#[cfg(test)]
pub fn work_of(root: &Path) -> PathBuf {
    let user = RealEnvironment.cache_dir();
    // A project that cannot be read sets no place for its cache.
    let read = read_configuration(&RealFileSystem, root).ok();
    let set = read.and_then(|read| read.cache(root, user.as_deref()));
    let cache = set.or_else(|| Some(user?.join("mergus")));
    work_folder(&cache.unwrap(), root)
}

/// The rows of the seed `codes`.
const CODES: &str = "id\n7\n8\n";

/// A new, empty directory for the test `name`, under the target directory of the tests.
#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("mergus-cli-{name}"))
}

#[cfg(test)]
pub fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// Whether the DuckDB extensions `mergus run` loads, `ducklake`, `sqlite` and `httpfs`, are in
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
    for extension in [Extension::DuckLake, Extension::Sqlite, Extension::Httpfs] {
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

/// Runs `mergus <args>` in `root`: what it prints, its exit code and what it says apart.
#[cfg(test)]
pub fn said(root: &Path, args: &[&str]) -> (String, Option<i32>, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        // A trace of who runs the tests is not theirs (MG-REQ-1458.1).
        env: vec![("TRACEPARENT".to_owned(), String::new())],
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (
        String::from_utf8(output.stdout).unwrap(),
        output.code,
        stderr,
    )
}

/// The events the command `args`, given `--json`, printed in `root`, its exit code and its
/// standard error.
#[cfg(test)]
pub fn mergus(root: &Path, args: &[&str]) -> (Vec<Value>, Option<i32>, String) {
    let (stdout, code, stderr) = said(root, args);
    let events = stdout.lines();
    let events = events.map(|line| serde_json::from_str(line).unwrap());
    (events.collect(), code, stderr)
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
