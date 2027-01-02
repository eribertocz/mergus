#![no_main]

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use mergus_cycle::{ReadPorts, read_project, select};
use mergus_ports::FileSystem as _;
use mergus_ports::real::RealSqlParser;
use mergus_project::ReadProject;
use mergus_sim::{SimFileSystem, WrittenModel};

/// Three models, each reading the one before it, the first one a source.
static PROJECT: LazyLock<ReadProject> = LazyLock::new(|| {
    let files = SimFileSystem::new();
    let root = Path::new("/project");
    let models = [
        WrittenModel::external("raw.orders", &["id: int64"]),
        WrittenModel::sql(
            "intermediate.orders",
            &["raw.orders"],
            &["id: int64"],
            "SELECT id FROM orders",
        ),
        WrittenModel::sql(
            "gold.orders",
            &["intermediate.orders"],
            &["id: int64"],
            "SELECT id FROM orders",
        )
        .at("code/models/marts")
        .with("tags: [daily]"),
        WrittenModel::sql(
            "gold.totals",
            &["gold.orders"],
            &["id: int64"],
            "SELECT id FROM orders",
        )
        .at("code/models/marts")
        .with("tags: [daily]"),
    ];
    let own = [
        ("code/project.toml", "name = \"shop\"\n"),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n\
             [tables.orders]\n",
        ),
    ];
    let own = own.map(|(path, text)| (path.to_owned(), text.to_owned()));
    for (path, text) in own
        .into_iter()
        .chain(models.iter().flat_map(WrittenModel::files))
    {
        let path = root.join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    let ports = ReadPorts {
        files: &files,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    let project = read_project(&ports, root).unwrap();
    assert_eq!(project.models.len(), 3);
    project
});

/// The changed models: one, so that the selector of the changed models has something to find.
static CHANGED: LazyLock<BTreeSet<String>> =
    LazyLock::new(|| BTreeSet::from(["gold.orders".to_owned()]));

// The first line is the words of the selection, the second the value of `--exclude`.
libfuzzer_sys::fuzz_target!(|text: &str| {
    let (words, exclude) = match text.split_once('\n') {
        Some((words, exclude)) => (words, Some(exclude)),
        None => (text, None),
    };
    select(&PROJECT, &[words], exclude, &CHANGED).ok();
});
