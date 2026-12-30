//! What stage 6 reads of the options of each model, by name.

use std::path::Path;

use mergus_catalog::Grain;
use mergus_cycle::{ReadPorts, read_project};
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;

use super::partitions::partition_by;
use super::quality::{checks, options};

/// A project of `sales`, with `partition_by` and a check, and of `shops`, with neither.
fn project() -> ReadProject {
    let files = SimFileSystem::new();
    for (path, text) in [
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/models/gold/s/shops.sql", "SELECT 1 AS id"),
        (
            "code/models/gold/s/sales.sql",
            "SELECT 1 AS id, DATE '2026-01-01' AS day",
        ),
        (
            "code/models/gold/s/mergus.toml",
            "[sales]\npartition_by = \"date_trunc('day', day)\"\nchecks = { not_null = [\"id\"] }\n",
        ),
    ] {
        let path = Path::new("/p").join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    let ports = ReadPorts {
        files: &files,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    read_project(&ports, Path::new("/p")).unwrap()
}

#[test]
fn mg_req_0218_3_only_the_model_with_partition_by_has_partitions() {
    let read = project();
    let day = Some(("day".to_owned(), Grain::Day));
    assert_eq!(partition_by(&read, "sales"), day);
    assert_eq!(partition_by(&read, "shops"), None);
    assert_eq!(partition_by(&read, "none"), None);
}

#[test]
fn mg_req_0803_each_model_is_tested_by_its_own_checks() {
    let read = project();
    let name = |model| options(&read, model).map(|found| found.name.as_str());
    assert_eq!(name("sales"), Some("sales"));
    assert_eq!(name("shops"), Some("shops"));
    assert_eq!(name("none"), None);
    let parser = RealSqlParser::new();
    let count = |model| checks(&parser, &read, model).unwrap().len();
    assert_eq!(["sales", "shops", "none"].map(count), [1, 0, 0]);
}
