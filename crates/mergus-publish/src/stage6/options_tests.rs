//! What stage 6 reads of the options of each model, by name.

use std::path::Path;

use mergus_catalog::Grain;
use mergus_cycle::{ReadPorts, read_project};
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::{Effective, Origin, ReadProject, Setting};
use mergus_sim::SimFileSystem;

use super::partitions::partition_by;
use super::quality::{checks, options};

/// A project of `sales`, with `partition_by` and a check, and of `shops`, with neither.
fn project() -> ReadProject {
    let files = SimFileSystem::new();
    for (path, text) in [
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/gold/s/shops.model.yaml",
            "pauta: 1\nname: gold.s.shops\ncode: {duckdb: shops.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/gold/s/shops.sql", "SELECT 1 AS id"),
        (
            "code/models/gold/s/sales.model.yaml",
            "pauta: 1\nname: gold.s.sales\ncode: {duckdb: sales.sql}\n\
             columns: {id: {type: int32, required: true}, day: date}\n",
        ),
        (
            "code/models/gold/s/sales.sql",
            "SELECT 1 AS id, DATE '2026-01-01' AS day",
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
    let mut read = read_project(&ports, Path::new("/p")).unwrap();
    // The period of each row, which a declaration says with `parts`.
    let models = read.models.iter_mut();
    for model in models.filter(|model| model.options.name == "gold.s.sales") {
        let by = Effective::Single(Setting {
            value: "date_trunc('day', day)".into(),
            origin: Origin::Default,
        });
        model.options.options.insert("partition_by".to_owned(), by);
    }
    read
}

#[test]
fn mg_req_0218_3_only_the_model_with_partition_by_has_partitions() {
    let read = project();
    let day = Some(("day".to_owned(), Grain::Day));
    assert_eq!(partition_by(&read, "gold.s.sales"), day);
    assert_eq!(partition_by(&read, "gold.s.shops"), None);
    assert_eq!(partition_by(&read, "none"), None);
}

#[test]
fn mg_req_0803_each_model_is_tested_by_its_own_checks() {
    let read = project();
    let name = |model| options(&read, model).map(|found| found.name.as_str());
    assert_eq!(name("gold.s.sales"), Some("gold.s.sales"));
    assert_eq!(name("gold.s.shops"), Some("gold.s.shops"));
    assert_eq!(name("none"), None);
    let parser = RealSqlParser::new();
    let count = |model| checks(&parser, &read, model).unwrap().len();
    assert_eq!(
        ["gold.s.sales", "gold.s.shops", "none"].map(count),
        [1, 0, 0]
    );
}
