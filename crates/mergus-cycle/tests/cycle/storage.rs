//! raw and gold are separate stores (MG-REQ-0501).

use std::path::Path;

use mergus_cycle::{StorageProblem, check_storage};
use mergus_ports::{FileSystem, PortError};
use mergus_project::read_configuration;
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

/// Writes `project` as the `project.toml` of a project at `ROOT`.
fn project(project: &str) -> Result<SimFileSystem, PortError> {
    let fs = SimFileSystem::new();
    let root = Path::new(ROOT);
    fs.create_dir_all(root)?;
    fs.write(&root.join("project.toml"), project.as_bytes())?;
    Ok(fs)
}

/// The problems `check_storage` finds in `text`, a valid `project.toml`; any other failure
/// as its message.
fn try_problems(text: &str) -> Result<Vec<StorageProblem>, String> {
    let fs = project(text).map_err(|error| error.to_string())?;
    let root = Path::new(ROOT);
    let configuration = read_configuration(&fs, root).map_err(|error| error.to_string())?;
    check_storage(&fs, root, &configuration).map_err(|error| error.to_string())
}

#[test]
fn mg_req_0501_raw_and_gold_separate_credentials() {
    let problems = |text: &str| try_problems(text).unwrap();
    // MG-REQ-0501.1: `local` and `shared` locations differ and do not nest.
    let same = problems(&both(
        "profile = \"local\"\nlocation = \"lake\"",
        "profile = \"shared\"\nlocation = \"./lake/\"",
    ));
    assert_eq!(same.len(), 1);
    assert_eq!(same[0].code(), "MG-0501");
    assert_eq!(same[0].path(), "project.toml");
    assert_eq!(same[0].line(), 7);
    let message = same[0].to_string();
    assert!(
        message.contains("raw") && message.contains("gold"),
        "{message}"
    );
    assert!(message.contains("`lake`"), "{message}");

    let nested = problems(&both(
        "profile = \"local\"\nlocation = \"lake/raw\"",
        "profile = \"local\"\nlocation = \"lake\"",
    ));
    assert_eq!(nested.len(), 1);
    assert!(nested[0].to_string().contains("`lake`"), "{}", nested[0]);
    let inside = problems(&both(
        "profile = \"shared\"\nlocation = \"/data\"",
        "profile = \"shared\"\nlocation = \"/data/gold\"",
    ));
    assert_eq!(inside.len(), 1);

    let apart = problems(&both(
        "profile = \"local\"\nlocation = \"lake/raw\"",
        "profile = \"local\"\nlocation = \"lake/rawgold\"",
    ));
    assert!(apart.is_empty(), "{apart:?}");
}

#[test]
fn mg_req_0501_cloud_catalogs_and_prefixes_differ() {
    let problems = |text: &str| try_problems(text).unwrap();
    // MG-REQ-0501.2: with `cloud`, catalogs and location prefixes differ.
    let catalog = problems(&both(
        "profile = \"cloud\"\nlocation = \"s3://raw\"\ncatalog = { secret = \"lake\" }",
        "profile = \"cloud\"\nlocation = \"s3://gold\"\ncatalog = { secret = \"lake\" }",
    ));
    assert_eq!(catalog.len(), 1);
    assert_eq!(catalog[0].code(), "MG-0501");
    assert_eq!(catalog[0].line(), 9);
    assert!(
        catalog[0].to_string().contains("`{ secret = \"lake\" }`"),
        "{}",
        catalog[0]
    );

    let prefix = problems(&both(
        "profile = \"cloud\"\nlocation = \"s3://lake/raw\"\ncatalog = { secret = \"raw\" }",
        "profile = \"cloud\"\nlocation = \"s3://lake\"\ncatalog = { secret = \"gold\" }",
    ));
    assert_eq!(prefix.len(), 1);
    assert!(
        prefix[0].to_string().contains("`s3://lake`"),
        "{}",
        prefix[0]
    );

    let separate = problems(&both(
        "profile = \"cloud\"\nlocation = \"s3://raw\"\ncatalog = { secret = \"raw\" }",
        "profile = \"cloud\"\nlocation = \"s3://gold\"\ncatalog = { secret = \"gold\" }",
    ));
    assert!(separate.is_empty(), "{separate:?}");

    // Only raw and gold are compared; ops may share either one.
    let ops = problems(
        "name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"raw\"\n\
         [ops]\nprofile = \"local\"\nlocation = \"raw\"\n",
    );
    assert!(ops.is_empty(), "{ops:?}");
}

/// A `project.toml` whose `[raw]` and `[gold]` hold the keys `raw` and `gold`.
fn both(raw: &str, gold: &str) -> String {
    format!("name = \"sales\"\n[raw]\n{raw}\n[gold]\n{gold}\n")
}
