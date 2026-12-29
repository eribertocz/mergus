//! A project whose store is `/work/store`, and the manifests its environments published.

use std::fmt::Debug;
use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogStore, ManifestId, Publication, Sealed, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::tables::AUDIT_LOG;
use mergus_ops::{OpsPlace, OpsSettings, OpsStore};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealRandom};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Environment as _, FileSystem, PortError,
    Random as _, SqlValue, Timestamp, sql,
};
use mergus_project::{Configuration, read_configuration};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimOperations};
use serde_json::{Value, json};

/// The root of the project.
pub(crate) const ROOT: &str = "/work/shop";

/// The `code/project.toml` of the project.
pub(crate) const PROJECT: &str = "name = \"shop\"\n[warehouse]\nlocation = \"/work/store\"\n";

/// The folder of its published documents.
pub(crate) const PUBLISHED: &str = "/work/shop/mergus/published";

/// 2026-11-22T23:15:14Z.
pub(crate) const NOW: Timestamp = Timestamp::from_unix_nanos(1_795_389_314_000_000_000);

/// A clock at [`NOW`].
pub(crate) fn clock() -> SimClock {
    SimClock::new(7, NOW, ClockFaults::default())
}

/// The project whose files are `entries`, each a path from the root and its text.
pub(crate) fn project(entries: &[(&str, &str)]) -> SimFileSystem {
    let files = SimFileSystem::new();
    for (path, text) in entries {
        write(&files, path, text);
    }
    files
}

/// Writes `text` to `path`, from the root of the project.
pub(crate) fn write(files: &SimFileSystem, path: &str, text: &str) {
    let path = Path::new(ROOT).join(path);
    files.create_dir_all(path.parent().unwrap()).unwrap();
    files.write(&path, text.as_bytes()).unwrap();
}

/// The text of the file at `path`, from the root of the project; `None` when it is not there.
pub(crate) fn text(files: &SimFileSystem, path: &str) -> Option<String> {
    let bytes = files.read(&Path::new(ROOT).join(path)).ok()?;
    Some(String::from_utf8(bytes).unwrap())
}

/// `value` as it is shown, with `/` in its paths on every system.
pub(crate) fn shown(value: &impl Debug) -> String {
    format!("{value:#?}").replace("\\\\", "/")
}

/// The configuration of the project as `prod` sees it.
pub(crate) fn configuration(files: &SimFileSystem) -> Configuration {
    let read = read_configuration(files, Path::new(ROOT)).unwrap();
    read.for_environment("prod").unwrap()
}

/// The identifier `<digit>` repeated.
pub(crate) fn id(digit: char) -> ManifestId {
    ManifestId::parse(&digit.to_string().repeat(32)).unwrap()
}

/// Publishes in `prod` one manifest without tables for each of `digits`, each after the one
/// before it and readable until `until`.
pub(crate) fn publish(files: &SimFileSystem, digits: &str, until: &str) -> Vec<Sealed> {
    publish_tables(files, digits, until, &json!({"catalogs": [], "tables": []}))
}

/// [`publish`], each manifest with the members `catalogs` and `tables` of `held`.
pub(crate) fn publish_tables(
    files: &SimFileSystem,
    digits: &str,
    until: &str,
    held: &Value,
) -> Vec<Sealed> {
    let store = CatalogStore::local(files, Path::new(PUBLISHED));
    let mut chain: Vec<Sealed> = Vec::new();
    for digit in digits.chars() {
        let mut manifest: MergusManifest = serde_json::from_value(json!({
            "contract": "mergus_manifest",
            "contract_version": 1,
            "manifest_id": id(digit).as_str(),
            "environment": "prod",
            "schema_document_id": { "origin": "ducklake:prod", "snapshot": "7" },
            "state_document_id": { "origin": "ducklake:prod", "snapshot": digit.to_string() },
            "published_at": format!("2026-11-2{digit}T12:00:00.000Z"),
            "readable_until": until,
            "catalogs": held["catalogs"],
            "tables": held["tables"],
            "model_hash": "sha256:00",
            "run_id": "0af7651916cd43dd8448eb211c80319c",
            "mergus_version": "0.5.0",
            "hash": "",
        }))
        .unwrap();
        let last = chain.last();
        manifest.previous_manifest_id = last.map(|last| last.manifest_id().as_str().to_owned());
        let sealed = seal(manifest, last.map(Sealed::hash)).unwrap();
        let schema: &[u8] = b"schema";
        store
            .publish(&Publication {
                schema: chain.is_empty().then_some(schema),
                state: b"state",
                manifest: &sealed,
                moved_at: NOW,
                clock: &clock(),
            })
            .unwrap();
        chain.push(sealed);
    }
    chain
}

/// Points `prod` to the manifest `id`, whatever it names now.
pub(crate) fn point(files: &SimFileSystem, id: &ManifestId) {
    let pointer = "mergus/published/catalog/envs/prod/latest";
    let mut value: Value = serde_json::from_str(&text(files, pointer).unwrap()).unwrap();
    assert!(value["manifest_id"].is_string(), "{value}");
    value["manifest_id"] = id.as_str().into();
    write(files, pointer, &value.to_string());
}

/// Operations of a project, in one real SQLite file, whatever path is asked for.
pub(crate) struct Ops {
    folder: PathBuf,
    engine: SimOperations,
}

impl Drop for Ops {
    /// A failing test leaves its files to look at.
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = RealFileSystem.remove_dir_all(&self.folder);
        }
    }
}

impl Ops {
    pub(crate) fn new() -> Self {
        // The temporary directory of the workspace's target directory.
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("upkeep-{:016x}", RealRandom::new().next_u64()));
        RealFileSystem.create_dir_all(&folder).unwrap();
        // The extension of SQLite comes from the cache of the user.
        let cache = RealEnvironment.cache_dir();
        let database = RealDatabase::new(&cache.unwrap_or_else(|| folder.clone()));
        let engine = SimOperations::in_file(Box::new(database), &folder.join("operations.sqlite"));
        Self { folder, engine }
    }

    /// Creates the tables of operations when they are missing, and adds `line` to the audit log.
    pub(crate) fn audited(&self, line: &str) {
        let place = OpsPlace::in_project(Path::new(ROOT));
        let settings = OpsSettings::new(place, PathBuf::from("/scratch"), None);
        let files = SimFileSystem::new();
        let mut store = OpsStore::open(self, &files, &settings, &clock()).unwrap();
        let insert = sql!(
            "INSERT INTO {log} VALUES (1, ?)",
            log = store.table(&AUDIT_LOG)
        );
        let line = [SqlValue::Text(line.to_owned())];
        store.execute(&insert, &line).unwrap();
    }
}

impl Database for Ops {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.engine.connect(location)
    }
}
