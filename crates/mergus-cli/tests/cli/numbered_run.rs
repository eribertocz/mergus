//! MG-REQ-0639: a SQL model and a Polars model whose results hold names DuckDB cannot tell
//! apart publish gold under the numbered names, the same on a second run, and the run report
//! says so; a Polars step read only by Polars steps keeps both names. With the real binary,
//! the real Python child and `polars`, DuckLake and Menura. The test skips when one of them
//! is missing and `CI` is unset; in CI it fails instead.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogStore, DocumentId, DocumentKind};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::{
    RealDatabase, RealEnvironment, RealFileSystem, RealProcess, RealPython, RealRandom,
};
use mergus_ports::{
    Database, DatabaseLocation, Environment, Extension, FileSystem, PortError, Process,
    ProcessCommand, Python, Random,
};
use serde_json::Value;

const PROJECT: &str = "name = \"hr\"\n\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n";

/// A SQL model whose result gives `nombre`, `Nombre`, `id` and `id`.
const PEOPLE: &str = "SELECT 1 AS nombre, 2 AS \"Nombre\", 3 AS id, 4 AS id";

/// A Polars model: `prepare`, read only by Polars, gives `nombre` and `Nombre`, which the
/// result reads by name; the result gives `nombre`, `Nombre` and `NOMBRE`.
const PEOPLE_PY: &str = r#"import polars as pl


def prepare(people):
    return people.select(pl.col("nombre"), pl.col("Nombre_1").alias("Nombre"))


def people_py(prepare):
    return prepare.select("nombre", "Nombre", (pl.col("nombre") * 10).alias("NOMBRE"))
"#;

/// The Ossie model of the project: one dataset, with the roles Menura asks for.
const OSSIE: &str = r#"version: "0.1.1"
semantic_model:
  - name: hr
    custom_extensions:
      - vendor_name: COMMON
        data: '{"namespace": "menura", "version": 1, "security_context": {"roles": ["analyst"], "attributes": []}}'
    datasets:
      - name: people
        source: gold.hr.people
        fields:
          - name: nombre
            expression: {dialects: [{dialect: ANSI_SQL, expression: nombre}]}
        custom_extensions:
          - vendor_name: COMMON
            data: '{"namespace": "menura", "version": 1, "access": {"mode": "roles", "roles": ["analyst"]}}'
"#;

/// The lines the run report gives.
const LINES: [&str; 4] = [
    "people, step people: Nombre is stored as Nombre_1, because nombre exists",
    "people, step people: id is stored as id_1, because id exists",
    "people_py, step people_py: Nombre is stored as Nombre_1, because nombre exists",
    "people_py, step people_py: NOMBRE is stored as NOMBRE_2, because nombre exists",
];

/// A new project of the two models, under the target directory of the tests.
fn project() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-cli-numbered-{:016x}",
        RealRandom::new().next_u64()
    ));
    write(&root.join("project.toml"), PROJECT);
    let models = root.join("models").join("gold").join("hr");
    write(&models.join("people.sql"), PEOPLE);
    write(&models.join("people_py.py"), PEOPLE_PY);
    write(&root.join("ossie").join("latest"), "hr.yaml\n");
    write(&root.join("ossie").join("hr.yaml"), OSSIE);
    root
}

fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// Whether the DuckDB extension `ducklake`, which gold needs, is in the cache of `mergus run`
/// or can be downloaded. `false` skips the test, unless `CI` is set: then it fails.
fn has_ducklake() -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!ci, "no user cache directory in CI");
        return false;
    };
    let database = RealDatabase::new(&cache_dir);
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    match session.load_extension(Extension::DuckLake) {
        Ok(()) => true,
        Err(PortError::ExtensionUnavailable { .. }) if !ci => false,
        Err(error) => panic!("the DuckDB extension `ducklake`: {error}"),
    }
}

/// The exit code, the standard output and the standard error of `mergus run` in `root`.
fn run(root: &Path) -> (Option<i32>, String, String) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: vec!["run".to_owned()],
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    (
        output.code,
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Whether the Python the run finds for `root` imports `polars` and Menura is on `PATH`.
/// `false` skips the test, unless `CI` is set: then it fails.
fn ready(root: &Path) -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    let env = mergus_security::python_command(
        "python3",
        &[],
        &root.display().to_string(),
        &RealEnvironment,
    )
    .env;
    let polars = RealPython::locate(None, root, env).is_ok_and(|python| {
        let check = python.run("import site\nsite.main()\nimport polars\n", &[], root);
        check.is_ok_and(|output| output.code == Some(0))
    });
    let menura = ProcessCommand {
        program: "menura".to_owned(),
        args: Vec::new(),
        current_dir: None,
        env: Vec::new(),
        clear_env: false,
    };
    let menura = !matches!(RealProcess.run(&menura), Err(PortError::NotFound(_)));
    assert!(
        (polars && menura) || !ci,
        "polars or Menura is missing in CI"
    );
    polars && menura
}

/// The names of the columns of each relation of the schema the latest manifest of `root`
/// published, by relation.
fn published(root: &Path) -> Vec<(String, Vec<String>)> {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
    let id = catalog.latest("prod").unwrap().expect("a manifest");
    let manifest: MergusManifest =
        serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap();
    let schema_id = DocumentId {
        origin: manifest.schema_document_id.origin.clone(),
        snapshot: manifest.schema_document_id.snapshot.clone(),
    };
    let bytes = catalog
        .read_document(DocumentKind::Schema, &schema_id)
        .unwrap();
    let schema: Value = serde_json::from_slice(&bytes).unwrap();
    schema["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|relation| {
            let names = relation["columns"]
                .as_array()
                .unwrap()
                .iter()
                .map(|column| column["name"].as_str().unwrap().to_owned())
                .collect();
            (relation["source"].as_str().unwrap().to_owned(), names)
        })
        .collect()
}

/// The relations gold holds after each run.
fn expected() -> Vec<(String, Vec<String>)> {
    let owned = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    vec![
        (
            "gold.hr.people".to_owned(),
            owned(&["nombre", "Nombre_1", "id", "id_1"]),
        ),
        (
            "gold.hr.people_py".to_owned(),
            owned(&["nombre", "Nombre_1", "NOMBRE_2"]),
        ),
    ]
}

#[test]
fn mg_req_0639_clashing_names_publish_numbered_in_gold() {
    let root = project();
    if !has_ducklake() || !ready(&root) {
        return;
    }
    let (code, stdout, stderr) = run(&root);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    for line in LINES {
        assert!(stdout.contains(line), "{stdout}");
    }
    assert_eq!(published(&root), expected());

    // Python leaves `__pycache__` next to the model, which a second run refuses as a folder
    // of models (MG-0302) whatever the model's columns.
    let cache = root
        .join("models")
        .join("gold")
        .join("hr")
        .join("__pycache__");
    if RealFileSystem.exists(&cache).unwrap() {
        RealFileSystem.remove_dir_all(&cache).unwrap();
    }
    let (code, stdout, stderr) = run(&root);
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    assert_eq!(published(&root), expected());
}
