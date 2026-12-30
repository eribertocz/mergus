//! What tells that a load changed its table (MG-REQ-0711.1).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, RecordBatchIterator, StringArray};
use mergus_ports::FileSystem as _;
use mergus_project::read_configuration;
use mergus_sim::SimFileSystem;

use super::{Told, declared, left};
use crate::TableLoads;

/// The configuration of a project whose sources are `sources`, each a name and its text.
fn told(sources: &[(&str, &str)]) -> Vec<(String, &'static str)> {
    let files = SimFileSystem::new();
    let write = |path: &str, text: &str| {
        let path = Path::new("/p").join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    };
    write("code/project.toml", "name = \"sales\"\n");
    for (name, text) in sources {
        write(&format!("code/sources/{name}.toml"), text);
    }
    let configuration = read_configuration(&files, Path::new("/p")).unwrap();
    declared(&configuration)
        .into_iter()
        .map(|(name, read)| {
            let told = match read.told {
                Told::Never => "never",
                Told::ByRows => "rows",
                Told::ByFiles => "files",
            };
            (name, told)
        })
        .collect()
}

#[test]
fn mg_req_0711_what_tells_a_change_of_each_table() {
    let tables = "\n[tables.keyed]\nkey = \"id\"\n\n[tables.whole]\n";
    let database = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"e.duckdb\"\n";
    let off = format!("{database}raw = false\n{tables}");
    let database = format!("{database}{tables}");
    let files = "kind = \"files\"\nlocation = \"data\"\n\
                 [tables.keyed]\npath = \"k.csv\"\nformat = \"csv\"\nkey = \"id\"\n\
                 [tables.whole]\npath = \"w.csv\"\nformat = \"csv\"\n";
    let found = [
        ("erp", database.as_str()),
        ("off", &off),
        ("exports", files),
    ];
    // The three connections name their tables alike, so each is read in a project of its own.
    let found: Vec<_> = found.iter().flat_map(|one| told(&[*one])).collect();
    let current: Vec<(&str, &str)> = found
        .iter()
        .filter(|(name, _)| !name.contains("changes"))
        .map(|(name, told)| (name.as_str(), *told))
        .collect();
    let expected = [
        ("raw.keyed", "rows"),
        ("raw.whole", "never"),
        ("raw.keyed", "never"),
        ("raw.whole", "never"),
        ("raw.keyed", "rows"),
        ("raw.whole", "files"),
    ];
    assert_eq!(current, expected);
}

#[test]
fn mg_req_0711_a_file_whose_rows_left_changes_its_table() {
    let files = [
        ("1", "a", "read"),
        ("1", "b", "read"),
        ("2", "a", "touched"),
        ("3", "a", "read"),
        ("4", "c", "read"),
        ("5", "b", "duplicate"),
        ("6", "d", "duplicate"),
        ("failed", "a", "read"),
    ];
    let column = |value: fn(&(&'static str, &'static str, &'static str)) -> &'static str| {
        Arc::new(StringArray::from_iter_values(files.iter().map(value))) as ArrayRef
    };
    let batch = RecordBatch::try_from_iter([
        ("load_id", column(|row| row.0)),
        ("path", column(|row| row.1)),
        ("status", column(|row| row.2)),
    ]);
    let batch = batch.unwrap();
    let schema = batch.schema();
    let order = ["1", "2", "3", "4", "5", "6"].into_iter().zip(1..);
    let loads = TableLoads {
        ok_order: order.map(|(id, at)| (at, id.to_owned())).collect(),
        ..TableLoads::default()
    };
    let rows = Box::new(RecordBatchIterator::new([Ok(batch)], schema));
    let expected = ["3", "5"].map(str::to_owned);
    assert_eq!(left(rows, &loads).unwrap(), BTreeSet::from(expected));
}
