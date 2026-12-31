//! The columns the models see of a `files` source, described before any load.

use std::collections::BTreeSet;
use std::path::PathBuf;

use mergus_cycle::{ReadPorts, read_project};
use mergus_load::{InputPorts, InputStores, RunInputs};
use mergus_ports::FileSystem;
use mergus_ports::real::{RealDatabase, RealFileSystem, RealSqlParser};

use crate::inputs::shared::Shared;
use crate::inputs::world::{World, column_names, plan};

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

/// MG-REQ-0704: a run plans with the columns its files have, before it loads them,
/// without a `block` one, which raw does not hold (MG-REQ-1031.3).
#[test]
fn mg_req_0704_the_columns_of_files_are_known_before_their_load() {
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
    };
    let stores = InputStores {
        store: Box::new(Shared::default()),
        version: None,
        pii_key: None,
        witness: None,
    };
    let plan = plan(&project, &BTreeSet::new());
    let mut attach = |_: &_, _: &_| panic!("files are not attached");
    let inputs = RunInputs::with_stores(&ports, &project, &plan, stores, &mut attach).unwrap();
    let columns = column_names(&inputs.columns()["raw.orders"]);
    assert_eq!(columns[..2], ["id BIGINT", "city VARCHAR"]);
    assert_eq!(
        columns[2..4],
        ["_source_file VARCHAR", "_source_row BIGINT"]
    );
}
