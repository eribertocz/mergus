//! MG-REQ-0517: `mergus run`, the real binary on real DuckDB files, reads the sources with
//! `raw = false` in place, in the same run as the seeds it loads into raw. The tests skip
//! when the DuckDB extensions the run loads are not cached and cannot be downloaded and `CI`
//! is unset; in CI they fail instead.

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess, RealRandom};
use mergus_ports::{
    Database, DatabaseLocation, Environment, Extension, FileSystem, PortError, Process,
    ProcessCommand, Random, SqlValue,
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
fn new_project(name: &str) -> PathBuf {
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
fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// The source `name`, with `raw = false`, of the table `sales` of the DuckDB file at
/// `location` under `root`, which holds the sale ids `ids`.
#[cfg(test)]
fn raw_off_source(root: &Path, name: &str, location: &str, ids: &[i64]) {
    let source = format!(
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"{location}\"\nraw = false\n\
         \n[tables.sales]\nkey = \"sale_id\"\ndeletes = \"none\"\n"
    );
    write(&root.join("sources").join(format!("{name}.toml")), &source);
    let path = root.join(location);
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    let database = RealDatabase::new(&root.join("cache"));
    let mut file = database.connect(&DatabaseLocation::File(path)).unwrap();
    file.execute("CREATE TABLE sales (sale_id BIGINT)", &[])
        .unwrap();
    for id in ids {
        file.execute("INSERT INTO sales VALUES (?)", &[SqlValue::Integer(*id)])
            .unwrap();
    }
}

/// Whether the DuckDB extensions `mergus run` loads for raw, `ducklake` and `httpfs`, are in
/// its cache or can be downloaded. `false` skips the test, unless `CI` is set: then it fails.
#[cfg(test)]
fn has_extensions() -> bool {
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

/// The events `mergus run --json` printed in `root`, its exit code and its standard error.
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

/// The rows the step of `model` wrote, from its `step_finished` event.
#[cfg(test)]
fn rows(events: &[Value], model: &str) -> Value {
    let finished = events
        .iter()
        .find(|event| event["type"] == "step_finished" && event["model"] == model)
        .unwrap_or_else(|| panic!("no step of `{model}`: {events:?}"));
    assert_eq!(finished["status"], "succeeded", "{finished}");
    finished["rows"].clone()
}

#[test]
fn mg_req_0517_cli_run_reads_raw_off_source_in_place() {
    if !has_extensions() {
        return;
    }
    let root = new_project("raw-off-run");
    raw_off_source(&root, "erp", "erp.duckdb", &[1, 2, 3]);
    // One model reads the source in place and raw together, another raw only.
    let both = "SELECT sale_id FROM raw.erp__sales UNION ALL SELECT id FROM raw.seed__codes";
    write(&root.join("models").join("both.sql"), both);
    let codes = "SELECT id FROM raw.seed__codes";
    write(&root.join("models").join("codes.sql"), codes);
    let (events, code, stderr) = run(&root);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    assert_eq!(rows(&events, "both"), 5);
    assert_eq!(rows(&events, "codes"), 2);
}

#[test]
fn mg_req_0517_raw_off_sources_with_same_file_stem_do_not_collide() {
    if !has_extensions() {
        return;
    }
    let root = new_project("raw-off-stems");
    // Two sources whose files share the stem `erp`, and one whose file is named `raw`.
    raw_off_source(&root, "east", "east/erp.duckdb", &[1, 2]);
    raw_off_source(&root, "west", "west/erp.duckdb", &[3]);
    raw_off_source(&root, "lake", "raw.duckdb", &[4]);
    let sql = "SELECT sale_id FROM raw.east__sales \
               UNION ALL SELECT sale_id FROM raw.west__sales \
               UNION ALL SELECT sale_id FROM raw.lake__sales \
               UNION ALL SELECT id FROM raw.seed__codes";
    write(&root.join("models").join("all_ids.sql"), sql);
    let (events, code, stderr) = run(&root);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    assert_eq!(rows(&events, "all_ids"), 6);
}
