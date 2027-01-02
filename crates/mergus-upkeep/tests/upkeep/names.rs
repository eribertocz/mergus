//! The names that a table of a project cannot take (MG-REQ-0390.1).

use std::path::Path;

use mergus_contracts::Told as _;
use mergus_ports::FileSystem as _;
use mergus_project::{read_configuration, read_layout};
use mergus_sim::{SimFileSystem, WrittenModel};
use mergus_upkeep::{RenameError, Renamed};

const ROOT: &str = "/work/shop";

const SHOP: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"a.duckdb\"\n\
                    [tables.orders]\nkey = \"id\"\n[tables.lines]\nkey = \"id\"\n";

/// The models of the project of these tests.
fn models() -> [WrittenModel; 5] {
    let id = &["id: int64"];
    [
        WrittenModel::external("raw.orders", id),
        WrittenModel::external("raw.ORDERS__changes", id).at("code/sources/changes"),
        WrittenModel::external("raw.seed__countries", id),
        WrittenModel::sql(
            "intermediate.clean",
            &["o: raw.orders"],
            id,
            "SELECT id FROM o",
        ),
        WrittenModel::sql(
            "gold.sold",
            &["c: intermediate.clean", "o: raw.orders"],
            id,
            "SELECT id FROM c JOIN o USING (id)",
        ),
    ]
}

/// The files of a project of `models` that loads `raw.orders` and `raw.lines`.
fn files(models: &[WrittenModel]) -> SimFileSystem {
    let seeds = "name = \"shop\"\n[seeds.countries]\ncolumns = { id = \"BIGINT\" }\n";
    let more = [
        ("code/project.toml", seeds),
        ("code/sources/shop.toml", SHOP),
    ];
    let written = models.iter().flat_map(WrittenModel::files);
    let more = more.map(|(path, text)| (path.to_owned(), text.to_owned()));
    let files = SimFileSystem::new();
    for (path, text) in written.chain(more) {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

/// MG-REQ-0390.1: a new name is refused when it is no name for the table, or is that of another.
// size: one project and the names that each table refuses
#[test]
fn mg_req_0390_1_a_name_that_a_table_cannot_have_is_refused() {
    let root = Path::new(ROOT);
    let files = files(&models());
    let (layout, configuration) = (
        read_layout(&files, root).unwrap(),
        read_configuration(&files, root).unwrap(),
    );
    let renamed = Renamed {
        files: &files,
        root,
        layout: &layout,
        configuration: &configuration,
    };
    let refused = |from: &str, to: &str| renamed.plan(from, to).unwrap_err();
    let mut said = Vec::new();
    for (from, to, loaded) in [
        ("raw.orders", "gold.orders", true),
        ("raw.orders", "raw.sold__changes", true),
        ("gold.sold", "raw.sold", false),
        ("gold.sold", "sold", false),
    ] {
        let error = refused(from, to);
        let RenameError::NotAName { loaded: of, .. } = &error else {
            panic!("{from} to {to}: {error:?}");
        };
        assert_eq!(*of, loaded, "{from} to {to}");
        said.push(error.text().to_string().replace(to, "it"));
    }
    assert!(
        said[0] == said[1] && said[1] != said[2] && said[2] == said[3],
        "{said:?}"
    );
    for (from, to, path) in [
        ("raw.orders", "raw.LINES", "code/sources/shop.toml"),
        ("raw.orders", "raw.orders", "code/sources/orders.model.yaml"),
        ("raw.lines", "raw.lines", ""),
        (
            "gold.sold",
            "Intermediate.Clean",
            "code/models/clean.model.yaml",
        ),
        ("gold.sold", "gold.sold", "code/models/sold.model.yaml"),
    ] {
        match renamed.plan(from, to) {
            Err(RenameError::Taken { path: of, .. }) => assert_eq!(of, path, "{from} to {to}"),
            other => assert!(path.is_empty(), "{from} to {to}: {other:?}"),
        }
    }
    // Another case is another name for the same table.
    for (from, to) in [("raw.orders", "raw.Orders"), ("gold.sold", "gold.SOLD")] {
        let plan = renamed.plan(from, to).unwrap();
        assert!(!plan.lines.is_empty(), "{from} to {to}");
    }
}
