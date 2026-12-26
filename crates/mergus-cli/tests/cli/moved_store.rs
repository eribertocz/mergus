//! MG-REQ-0530: a store that was copied or moved to another folder works from its new place with
//! the real binary, and never reads or writes the store it was copied from.

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    Database, DatabaseLocation, EntryKind, Environment, Extension, FileSystem, Process,
    ProcessCommand, quote_identifier, quote_literal, sql,
};

use crate::support::{has_extensions, mergus, new_project, write};

/// The ids of the table `kept`: more than DuckLake keeps in the catalog itself, so that they are in
/// a data file.
const KEPT: std::ops::RangeInclusive<i64> = 1..=100;

/// The CSV file of [`KEPT`].
fn many() -> String {
    KEPT.fold("id\n".to_owned(), |text, id| format!("{text}{id}\n"))
}

/// Every file under `folder`, by its path relative to it, with its bytes.
fn files(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for path in RealFileSystem.list_dir(&next).unwrap() {
            if RealFileSystem.entry(&path).unwrap().kind == EntryKind::Directory {
                folders.push(path);
            } else {
                let name = path.strip_prefix(folder).unwrap().to_path_buf();
                found.insert(name, RealFileSystem.read(&path).unwrap());
            }
        }
    }
    found
}

/// Copies every file under `from` to the same place under `to`.
fn copy(from: &Path, to: &Path) {
    for (name, bytes) in files(from) {
        let path = to.join(name);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, &bytes).unwrap();
    }
}

/// The folder that holds a new project `shop`, its raw and its ops, published once: the raw and
/// the ops are beside the project, and gold is in it.
fn home(name: &str) -> PathBuf {
    let home = new_project(name).parent().unwrap().join("here");
    let root = home.join("shop");
    write(
        &root.join("project.toml"),
        "name = \"shop\"\n\n[raw]\nprofile = \"local\"\nlocation = \"../shop-raw\"\n\n[ops]\nprofile = \"local\"\nlocation = \"../shop-ops\"\n\
         \n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n\n[environments.staging]\ngold = { profile = \"local\", location = \"gold\" }\n\n[seeds.codes]\ncolumns = { id = \"BIGINT\" }\n\n[seeds.kept]\ncolumns = { id = \"BIGINT\" }\n",
    );
    write(&root.join("seeds").join("codes.csv"), "id\n1\n2\n");
    write(&root.join("seeds").join("kept.csv"), &many());
    let models = root.join("models").join("gold").join("sales");
    write(
        &models.join("codes.sql"),
        "SELECT id FROM raw.seed__codes\n",
    );
    write(&models.join("kept.sql"), "SELECT id FROM raw.seed__kept\n");
    ran(&root, &["run"]);
    home
}

/// Runs `mergus <args>` in `root`, which succeeds.
fn ran(root: &Path, args: &[&str]) {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(0), "{args:?} in {root:?}: {events:#?}\n{stderr}");
}

/// Runs `mergus <args>` in `root`, which stops with one error: its code and its message.
fn stopped(root: &Path, args: &[&str]) -> (String, String) {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    assert_ne!(code, Some(0), "{args:?}: {events:#?}\n{stderr}");
    let told = events.iter().filter(|event| event["type"] == "diagnostic");
    let told: Vec<_> = told.filter(|event| event["severity"] == "error").collect();
    assert_eq!(told.len(), 1, "{events:#?}\n{stderr}");
    let text = |member: &str| told[0][member].as_str().unwrap().to_owned();
    (text("code"), text("message"))
}

/// The current manifest of `environment` in the gold of `root`.
fn manifest(root: &Path, environment: &str) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
    let id = catalog.latest(environment).unwrap().unwrap();
    serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap()
}

/// The ids of the table `name` of the catalog file `catalog`, opened as a reader outside Mergus
/// opens it: by the catalog alone, which says where the data is (MG-REQ-0254.8).
fn read_alone(catalog: &Path, name: &str) -> Vec<i64> {
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    session.load_extension(Extension::DuckLake).unwrap();
    let attach = sql!(
        "ATTACH {at} AS lake (READ_ONLY)",
        at = quote_literal(&format!("ducklake:{}", catalog.display()))
    );
    session.execute(&attach, &[]).unwrap();
    let query = sql!(
        "SELECT id::BIGINT FROM lake.{table} ORDER BY 1",
        table = quote_identifier(name)
    );
    let batches = session.query_arrow(&query, &[]).unwrap();
    let ids = batches.iter().flat_map(|batch| {
        let ids = batch.column(0).as_primitive::<Int64Type>();
        ids.values().to_vec()
    });
    ids.collect()
}

/// The ids of the gold table of the model `model` that `prod` serves in `root`, read by its
/// catalog alone, once every table of the manifest names the gold of `root`.
fn served(root: &Path, model: &str) -> Vec<i64> {
    let manifest = manifest(root, "prod");
    let gold = RealFileSystem.canonicalize(&root.join("gold")).unwrap();
    for table in &manifest.tables {
        let place = Path::new(table.location.trim_start_matches("ducklake:"));
        let place = RealFileSystem.canonicalize(place).unwrap();
        assert!(place.starts_with(&gold), "{place:?} is not in {gold:?}");
    }
    let name = format!("gold.sales.{model}");
    let table = manifest.tables.iter().find(|table| table.name == name);
    read_alone(&gold.join("catalog.ducklake"), &table.unwrap().physical)
}

/// Commits the files of the project `root` to a new repository, on the branch `main`, which a
/// promotion asks for.
fn committed(root: &Path) {
    write(&root.join(".gitignore"), ".mergus/\ngold/\n");
    for args in [
        &["init", "--quiet", "--initial-branch", "main"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "shop",
        ],
    ] {
        let command = ProcessCommand {
            program: "git".to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            current_dir: Some(root.to_path_buf()),
            env: Vec::new(),
            clear_env: false,
        };
        let output = RealProcess.run(&command).unwrap();
        assert_eq!(output.code, Some(0), "{args:?}: {output:?}");
    }
}

/// Changes what the model `codes` of `root` gives, to ids from 11.
fn change(root: &Path) {
    let models = root.join("models").join("gold").join("sales");
    write(
        &models.join("codes.sql"),
        "SELECT id + 10 AS id FROM raw.seed__codes\n",
    );
}

#[test]
fn mg_req_0530_moved_store_works_in_its_new_place() {
    if !has_extensions() {
        return;
    }
    let home = home("moved");
    let before = files(&home);

    // The original stays in its place: neither run reads or writes it (MG-REQ-0530.4).
    let copied = home.with_file_name("copied");
    copy(&home, &copied);
    ran(&copied.join("shop"), &["run"]);
    change(&copied.join("shop"));
    ran(&copied.join("shop"), &["run"]);
    assert_eq!(served(&copied.join("shop"), "codes"), [11, 12]);
    // The table this run did not compute names the new place too (MG-REQ-0530.2).
    assert_eq!(
        served(&copied.join("shop"), "kept"),
        KEPT.collect::<Vec<_>>()
    );
    assert_eq!(files(&home), before);

    // The original is gone, and the first run after the move changes a model.
    let moved = home.with_file_name("moved");
    copy(&home, &moved);
    let gone = home.with_file_name("gone");
    RealFileSystem.rename_dir(&home, &gone).unwrap();
    change(&moved.join("shop"));
    write(&moved.join("shop/seeds/codes.csv"), "id\n1\n2\n3\n");
    ran(&moved.join("shop"), &["run"]);
    assert_eq!(served(&moved.join("shop"), "codes"), [11, 12, 13]);
    assert_eq!(
        served(&moved.join("shop"), "kept"),
        KEPT.collect::<Vec<_>>()
    );
    assert_eq!(files(&gone), before);

    // The manifest of the old place is not published again (MG-REQ-0530.5).
    let (code, message) = stopped(&moved.join("shop"), &["rollback", "prod", "--yes"]);
    assert_eq!(code, "MG-1214", "{message}");
    assert_eq!(served(&moved.join("shop"), "codes"), [11, 12, 13]);
}

/// Every command works on a store that moved, those that only read before the first run that
/// writes, and the environments that share it (MG-REQ-0530.1).
#[test]
fn mg_req_0530_every_command_and_environment_reads_the_new_place() {
    if !has_extensions() {
        return;
    }
    let home = home("moved-commands");
    let moved = home.with_file_name("moved");
    copy(&home, &moved);
    let gone = home.with_file_name("gone");
    RealFileSystem.rename_dir(&home, &gone).unwrap();
    let root = moved.join("shop");
    for args in [
        &["plan"][..],
        &["preview", "codes"],
        &["status"],
        &["audit", "gold.sales.codes", "--at", "2999-01-01T00:00:00Z"],
    ] {
        let (events, code, stderr) = mergus(&root, &[args, &["--json"]].concat());
        assert_eq!(code, Some(0), "{args:?}: {events:#?}\n{stderr}");
    }
    change(&root);
    committed(&root);
    ran(&root, &["run", "--env", "staging"]);
    ran(&root, &["promote", "staging", "--to", "prod", "--yes"]);
    assert_eq!(served(&root, "codes"), [11, 12]);
    assert_eq!(served(&root, "kept"), KEPT.collect::<Vec<_>>());
}

/// `[raw]` in another folder than the one it was written to, the project in its place.
#[test]
fn mg_req_0530_raw_moves_alone() {
    if !has_extensions() {
        return;
    }
    let home = home("moved-raw");
    let root = home.join("shop");
    let raw = home.with_file_name("other-raw");
    copy(&home.join("shop-raw"), &raw);
    let old = files(&home.join("shop-raw"));
    let toml = String::from_utf8(RealFileSystem.read(&root.join("project.toml")).unwrap()).unwrap();
    write(
        &root.join("project.toml"),
        &toml.replace("../shop-raw", "../../other-raw"),
    );
    write(&root.join("seeds").join("codes.csv"), "id\n3\n");
    ran(&root, &["run"]);
    assert_eq!(served(&root, "codes"), [3]);
    assert_eq!(files(&home.join("shop-raw")), old);
}

/// A store without all its data files changes nothing, and names the file and the folder
/// (MG-REQ-0530.3).
#[test]
fn mg_req_0530_a_store_without_its_data_is_refused() {
    if !has_extensions() {
        return;
    }
    let home = home("moved-missing");
    for (store, zone) in [("shop-raw", "raw"), ("shop/gold", "gold")] {
        let moved = home.with_file_name(format!("without-{zone}"));
        copy(&home, &moved);
        let data = files(&moved.join(store));
        let mut data = data.keys().filter(|name| {
            name.extension()
                .is_some_and(|extension| extension == "parquet")
        });
        let lost = moved.join(store).join(data.next().unwrap());
        RealFileSystem.remove_file(&lost).unwrap();
        let before = files(&moved.join(store));
        let (code, message) = stopped(&moved.join("shop"), &["run"]);
        assert_eq!(code, "MG-0108", "{message}");
        let name = lost.file_name().unwrap().to_str().unwrap();
        assert!(message.contains(name), "{message}");
        assert_eq!(files(&moved.join(store)), before);
    }
}

/// A `data_path` the project sets keeps its check: both places are named, and no other process
/// is blamed (MG-REQ-0530.6).
#[test]
fn mg_req_0530_a_place_the_project_sets_is_checked() {
    if !has_extensions() {
        return;
    }
    let home = home("moved-set");
    let root = home.join("shop");
    let toml = String::from_utf8(RealFileSystem.read(&root.join("project.toml")).unwrap()).unwrap();
    let elsewhere = toml.replace(
        "[gold]\nprofile = \"local\"\nlocation = \"gold\"\n",
        "[gold]\nprofile = \"local\"\nlocation = \"gold\"\ndata_path = \"gold/other/\"\n",
    );
    assert_ne!(elsewhere, toml);
    write(&root.join("project.toml"), &elsewhere);
    let (code, message) = stopped(&root, &["run"]);
    assert_eq!(code, "MG-0902", "{message}");
    assert!(message.contains("gold/data"), "{message}");
    assert!(message.contains("gold/other"), "{message}");
    assert!(!message.contains("process"), "{message}");
}
