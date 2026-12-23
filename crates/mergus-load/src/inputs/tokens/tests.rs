//! The raw token of a table (MG-REQ-0711.1), read from raw and ops on the real DuckDB; the
//! test returns at once when an extension is not cached and cannot be downloaded, except in
//! CI.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::{DuckLakeError, zone_storage};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealRandom};
use mergus_ports::{Clock, Environment, FileSystem, PortError, Random, Timestamp};
use mergus_project::{ConfigFile, Configuration, Parameters, Source};
use mergus_sim::SimKeychain;
use mergus_source::DeclaredTable;
use serde_json::{Value, json};

use crate::{
    CatalogSecrets, RawError, RawLoad, TriggerCheck, Watermarks, load_raw, open_ops, open_raw,
};

/// The load of `app.orders` holding `rows`, each `(id, country)`.
fn orders(rows: &[(i64, &str)]) -> RawLoad {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("country", DataType::Utf8, false),
    ]));
    let ids: ArrayRef = Arc::new(Int64Array::from_iter_values(rows.iter().map(|row| row.0)));
    let countries: ArrayRef = Arc::new(StringArray::from_iter_values(rows.iter().map(|row| row.1)));
    RawLoad {
        source: "app".to_owned(),
        table: DeclaredTable {
            name: "orders".to_owned(),
            key: vec!["id".to_owned()],
            incremental: None,
        },
        load_id: format!("load-{}", rows.len()),
        extracted_at: Timestamp::from_unix_nanos(0),
        rows: vec![RecordBatch::try_new(Arc::clone(&schema), vec![ids, countries]).unwrap()],
        schema,
        deleted: Vec::new(),
    }
}

/// A new, empty directory under the target directory of the tests.
fn scratch() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(format!(
            "mergus-raw-tokens-{:016x}",
            RealRandom::new().next_u64()
        ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(RealClock::new())
}

/// Whether `error` says an extension is not cached and cannot be downloaded.
fn extension_unavailable(error: &RawError) -> bool {
    let RawError::Storage(AdapterError::Storage(inner)) = error else {
        return false;
    };
    matches!(
        inner.downcast_ref::<DuckLakeError>(),
        Some(DuckLakeError::Port(PortError::ExtensionUnavailable { .. }))
    )
}

/// The configuration of a project whose raw and ops lie under `dir`, with the source `app`.
fn stored(dir: &Path) -> Configuration {
    let orders = json!({"orders": {"key": "id"}});
    let app = json!({"kind": "database", "engine": "duckdb", "location": "app.duckdb",
        "tables": orders});
    let place = |zone: &str| {
        let location = dir.join(zone);
        RealFileSystem
            .create_dir_all(&location.join("data"))
            .unwrap();
        json!({"profile": "local", "location": location.display().to_string()})
    };
    let file = |path: &str, value: Value| ConfigFile {
        path: path.to_owned(),
        canonical: value.to_string(),
        value,
    };
    Configuration {
        project: file(
            "project.toml",
            json!({"raw": place("raw"), "ops": place("ops")}),
        ),
        sources: vec![Source {
            name: "app".to_owned(),
            file: file("sources/app.toml", app),
        }],
        parameters: Parameters::default(),
    }
}

/// Loads `rows` of `app.orders` as the load `id` of the project `project` at `root`.
fn load(
    database: &RealDatabase,
    (project, root): (&Configuration, &Path),
    id: &str,
    rows: &[(i64, &str)],
) -> Result<(), RawError> {
    let zones = zone_storage(project);
    let files = &RealFileSystem;
    let mut raw = open_raw(database, files, &zones[0], root, None, clock())?;
    let mut ops = open_ops(database, files, &zones[1], root, None, clock())?;
    let previous = raw.latest().unwrap();
    let marks = Watermarks {
        before: None,
        after: None,
        deletes_checked_at: None,
    };
    let mut load = orders(rows);
    id.clone_into(&mut load.load_id);
    let clock = RealClock::new();
    load_raw(&mut raw, &mut ops, &clock, &load, previous.as_ref(), &marks)?;
    Ok(())
}

#[test]
fn mg_req_0711_1_a_token_is_the_last_load_that_changed_a_row() {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return;
    };
    let (database, dir) = (RealDatabase::new(&cache), scratch());
    let (project, root) = (stored(&dir), dir.join("project"));
    RealFileSystem.create_dir_all(&root).unwrap();
    let place = (&project, root.as_path());
    match load(&database, place, "l1", &[(1, "PE")]) {
        Ok(()) => {}
        Err(error) if extension_unavailable(&error) => {
            assert!(!in_ci, "an extension is unavailable in CI: {error}");
            return;
        }
        Err(error) => panic!("{error}"),
    }
    let keychain = SimKeychain::new();
    let secrets = CatalogSecrets {
        environment: &RealEnvironment,
        keychain: &keychain,
        clock: clock(),
        witness: None,
    };
    let check = TriggerCheck {
        database: &database,
        files: &RealFileSystem,
        secrets: &secrets,
        root: &root,
        configuration: &project,
    };
    let token = || {
        let inputs = BTreeSet::from(["raw.app__orders".to_owned()]);
        let tokens = check.raw_tokens(&[], &inputs).unwrap();
        tokens["raw.app__orders"].clone()
    };
    assert_eq!(token().as_deref(), Some("l1"));
    load(&database, place, "l2", &[(1, "CL")]).unwrap();
    assert_eq!(token().as_deref(), Some("l2"));
    // A load without a changed row keeps the token.
    load(&database, place, "l3", &[]).unwrap();
    assert_eq!(token().as_deref(), Some("l2"));
}
