//! The columns that raw has of a `files` source.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mergus_cycle::{ReadPorts, read_project};
use mergus_load::{InputPorts, InputStores, RawLoads, Wanted};
use mergus_ports::FileSystem;
use mergus_ports::real::{RealDatabase, RealFileSystem, RealSqlParser};
use mergus_project::Source;
use mergus_source::SourceCare;

use crate::inputs::world::{World, loadable, run_all};

/// A project on disk whose one model reads a table of files; its directory.
#[cfg(test)]
fn written() -> PathBuf {
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "files-seen");
    for (path, text) in [
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/sources/exports.toml",
            "kind = \"files\"\nlocation = \"exports\"\n[tables.orders]\npath = \"*.csv\"\n\
             format = \"csv\"\n[pii]\n\"orders.phone\" = \"block\"\n",
        ),
        ("exports/a.csv", "id,city,phone\n1,Lima,555\n"),
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/o.model.yaml",
            "pauta: 1\nname: intermediate.o\ninputs: {orders: raw.orders}\n\
             code: {duckdb: o.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/o.sql", "SELECT id FROM orders"),
    ] {
        let path = root.join(path);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }
    root
}

/// MG-REQ-1031.3: raw has the columns of the files, without a `block` one.
#[test]
fn mg_req_1031_raw_has_the_columns_of_files_without_a_blocked_one() {
    let world = World::new(&[]);
    let root = written();
    let read_ports = ReadPorts {
        files: &RealFileSystem,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    let project = read_project(&read_ports, &root).unwrap();
    let ports = InputPorts {
        database: &RealDatabase::new(&root.join("cache")),
        files: &RealFileSystem,
        clock: &world.clock,
        random: &world.random,
        environment: "dev",
        work: &root,
    };
    let stores = InputStores {
        store: Box::new(world.store.clone()),
        version: None,
        pii_key: None,
        witness: None,
        stopped: BTreeMap::new(),
    };
    let attach = |_: &Source, _: &SourceCare| panic!("files are not attached");
    let (project, every) = (loadable(&project), Wanted::default());
    let loads = RawLoads::with_stores(&ports, project, every, stores, Box::new(attach)).unwrap();
    run_all(&loads).unwrap();
    let schema = world.store.latest("raw.orders").schema();
    let names: Vec<&String> = schema.fields().iter().map(|field| field.name()).collect();
    assert_eq!(names[..4], ["id", "city", "_source_file", "_source_row"]);
    assert!(!names.iter().any(|name| *name == "phone"));
}
