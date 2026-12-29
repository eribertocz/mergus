//! MG-REQ-0305.1: a file table whose key, delete column and `rename` target are named as the
//! table gives them, with spaces, letter case and accents, validates, loads, loads again
//! incrementally and resumes.

#![cfg(test)]

use std::path::Path;

use mergus_load::LoadMode;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_project::{Source, read_configuration};
use mergus_sim::SimFileSystem;
use mergus_source::{check_sources, declared_tables};

use crate::files::world::{LOCATION, World, sorted, statuses};

/// The source file: the key, the delete column, a `rename` target and a declared type, as
/// the table names them.
fn source_file() -> String {
    format!(
        "kind = \"files\"\nlocation = \"{LOCATION}\"\n\n[tables.orders]\npath = \"*.csv\"\n\
         format = \"csv\"\nkey = \"Sale ID\"\ndeletes = {{ column = \"Borrado\" }}\n\
         rename = {{ \"fecha mod\" = \"Fecha Modificación\" }}\n\
         columns = {{ \"Fecha Modificación\" = \"DATE\" }}\n"
    )
}

#[test]
fn mg_req_0305_column_names_as_the_table_gives_them_in_files() {
    let orders = validated();
    assert_eq!(declared_tables(&orders)[0].key, ["Sale ID"]);
    let header = "Sale ID,amount,fecha mod,Borrado\n";
    let mut world = World::new("column-names");
    world.write(
        "a.csv",
        format!("{header}1,10,2026-01-01,false\n").as_bytes(),
    );
    let first = world.load(&orders).unwrap();
    assert_eq!((first.mode, first.rows), (LoadMode::Full, 1));

    // A new file, and a file whose row changes the key of the first: incremental.
    world.write(
        "b.csv",
        format!("{header}2,20,2026-01-02,false\n").as_bytes(),
    );
    world.write(
        "c.csv",
        format!("{header}1,11,2026-01-03,false\n").as_bytes(),
    );
    let second = world.load(&orders).unwrap();
    assert_eq!((second.mode, second.rows), (LoadMode::Incremental, 2));
    assert_eq!(sorted(&world.current(), "Sale ID"), ["1", "2"]);
    assert_eq!(sorted(&world.current(), "amount"), ["11", "20"]);
    assert_eq!(
        sorted(&world.current(), "Fecha Modificación"),
        ["2026-01-02", "2026-01-03"]
    );

    resumes(&mut world, &orders, header);

    // A value that does not fit names its column as the table gives it.
    world.write(
        "f.csv",
        format!("{header}5,50,not a date,false\n").as_bytes(),
    );
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0417"));
    let message = error.to_string();
    assert!(message.contains("`Fecha Modificación`"), "{message}");
}

/// A crash after the first file's commit; the next load resumes and reads the second.
fn resumes(world: &mut World, orders: &Source, header: &str) {
    world.write(
        "d.csv",
        format!("{header}3,30,2026-01-04,false\n").as_bytes(),
    );
    world.write(
        "e.csv",
        format!("{header}4,40,2026-01-05,true\n").as_bytes(),
    );
    assert!(world.load_with(&RealFileSystem, orders, Some(1)).is_err());
    let resumed = world.load(orders).unwrap();
    assert!(resumed.resumed);
    assert_eq!(
        statuses(world, &resumed.load_id),
        ["d.csv read 1", "e.csv read 1"]
    );
    assert_eq!(sorted(&world.current(), "Sale ID"), ["1", "2", "3", "4"]);
}

/// The source `exports` of a project holding [`source_file`], read and checked as
/// `validate` does.
fn validated() -> Source {
    let files = SimFileSystem::new();
    let root = Path::new("/project");
    files.create_dir_all(&root.join("code/sources")).unwrap();
    files
        .write(&root.join("code/project.toml"), b"name = \"sales\"\n")
        .unwrap();
    files
        .write(
            &root.join("code/sources/exports.toml"),
            source_file().as_bytes(),
        )
        .unwrap();
    let configuration = read_configuration(&files, root).unwrap();
    let problems = check_sources(&files, root, &configuration).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    configuration.sources[0].clone()
}
