#![no_main]
#![allow(dead_code, reason = "a target calls one function of the binary")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use mergus_ports::FileSystem as _;
use mergus_project::{Identifiers, Renames, read_layout, read_model_options};
use mergus_sim::SimFileSystem;

include!(concat!(env!("OUT_DIR"), "/cli/src/modules.rs"));

/// Three models, each reading the one before it, the first one a source.
static PROJECT: LazyLock<models::Project> = LazyLock::new(|| {
    let files = SimFileSystem::new();
    let root = Path::new("/project");
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    };
    write("project.toml", "name = \"shop\"\n");
    write("models/marts/mergus.toml", "[all]\ntags = [\"daily\"]\n");
    let names = [
        "models/stg_orders.sql",
        "models/marts/orders.sql",
        "models/marts/totals.sql",
    ];
    for path in names {
        write(path, "SELECT 1 AS id\n");
    }
    let inputs = |name: &str| match name {
        "orders" => "stg_orders",
        "totals" => "orders",
        _ => "raw.erp__orders",
    };
    let layout = read_layout(&files, root).unwrap();
    let options = read_model_options(&files, root, &layout).unwrap();
    let renames = Renames::default();
    let mut identifiers = Identifiers::new(&renames);
    let models = options
        .into_iter()
        .map(|options| models::ProjectModel {
            identifier: identifiers.model(&options.name, &options.path),
            code: String::new(),
            definition_code: String::new(),
            tests: Vec::new(),
            inputs: vec![inputs(&options.name).to_owned()],
            parameters: Vec::new(),
            macros: BTreeMap::new(),
            published: true,
            options,
        })
        .collect();
    models::Project {
        root: root.to_path_buf(),
        sources: vec!["erp".to_owned()],
        models,
    }
});

/// The changed models: one, so that the selector of the changed models has something to find.
static CHANGED: LazyLock<BTreeSet<String>> =
    LazyLock::new(|| BTreeSet::from(["orders".to_owned()]));

// The first line is the words of the selection, the second the value of `--exclude`.
libfuzzer_sys::fuzz_target!(|text: &str| {
    let (words, exclude) = match text.split_once('\n') {
        Some((words, exclude)) => (words, Some(exclude)),
        None => (text, None),
    };
    if let Ok(selected) = selection::select(&PROJECT, &[words], exclude, &CHANGED) {
        selection::listing(&selected);
    }
});
