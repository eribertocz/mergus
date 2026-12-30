//! The manifest pins every table, one snapshot per DuckLake catalog, and a pinned version that
//! cannot be read fails typed (MG-REQ-0249, MG-REQ-0258, MG-REQ-0252).

#[cfg(test)]
use crate::common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use arrow::array::{Array, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use common::{manifest, manifest_id, objects, table};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    WriteMode,
};
use mergus_catalog::{
    CatalogStore, PinError, ReadError, Sealed, check_catalogs, ducklake_catalogs, pin, seal,
};
use mergus_contracts::generated::mergus_manifest_v1::{
    Catalog, MergusManifest, PinKind, Table, TableLevel,
};
use mergus_ports::Timestamp;
use mergus_ports::real::RealClock;
use mergus_sim::SimFileSystem;

/// The helpers and test adapters, which unwrap.
#[cfg(test)]
mod support {
    use super::*;

    /// A DuckLake store in memory: the value of each table at each snapshot.
    #[derive(Default)]
    pub struct Lake {
        versions: Mutex<BTreeMap<(String, String), i64>>,
    }

    impl Lake {
        pub fn put(&self, table: &str, version: &str, value: i64) {
            self.versions
                .lock()
                .unwrap()
                .insert((table.to_owned(), version.to_owned()), value);
        }

        pub fn drop_version(&self, version: &str) {
            self.versions
                .lock()
                .unwrap()
                .retain(|(_, kept), _| kept != version);
        }
    }

    impl StorageAdapter for Lake {
        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }

        fn write(&mut self, _: &str, _: WriteMode, _: BatchStream) -> Result<(), AdapterError> {
            Err(AdapterError::Storage("read only".into()))
        }

        fn commit(&mut self) -> Result<VersionRef, AdapterError> {
            Err(AdapterError::Storage("read only".into()))
        }

        fn discard(&mut self) -> Result<(), AdapterError> {
            Err(AdapterError::Storage("read only".into()))
        }

        fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
            Ok(PinRecipe::new(format!(
                r#"{{"format":"ducklake","table":"{table}","version":"{}"}}"#,
                version.as_str()
            )))
        }

        fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
            let key = (table.to_owned(), version.as_str().to_owned());
            let value = *self.versions.lock().unwrap().get(&key).ok_or_else(|| {
                AdapterError::VersionUnavailable {
                    table: table.to_owned(),
                    version: version.clone(),
                }
            })?;
            let schema = Arc::new(Schema::new(vec![Field::new("v", DataType::Int64, false)]));
            let column = Arc::new(Int64Array::from(vec![value]));
            let batch = RecordBatch::try_new(schema.clone(), vec![column]).unwrap();
            Ok(Box::new(RecordBatchIterator::new([Ok(batch)], schema)))
        }

        fn expire(&mut self, _: &Retention) -> Result<(), AdapterError> {
            Ok(())
        }
    }

    /// The one value a pinned read returns.
    pub fn value(stream: BatchStream) -> i64 {
        let batches: Vec<RecordBatch> = stream.map(Result::unwrap).collect();
        let column = batches[0].column(0);
        let column = column.as_any().downcast_ref::<Int64Array>().unwrap();
        assert_eq!(column.len(), 1);
        column.value(0)
    }

    /// A DuckLake table entry of `location`, pinned by the recipe the adapter returns.
    pub fn entry(lake: &Lake, name: &str, location: &str, snapshot: &str, token: &str) -> Table {
        let mut entry = table();
        entry.name = name.to_owned();
        entry.physical = format!("gold.{name}");
        entry.location = location.to_owned();
        let recipe = lake
            .pin_recipe(&entry.physical, &VersionRef::new(snapshot))
            .unwrap();
        entry.pin = pin(&recipe).unwrap();
        entry.data_version = Some(snapshot.to_owned());
        entry.data_token = Some(token.to_owned());
        entry
    }

    /// A manifest of `tables`, with the `catalogs[]` they give.
    pub fn with_tables(digit: char, tables: Vec<Table>) -> MergusManifest {
        let mut body = manifest(&manifest_id(digit), None);
        body.catalogs = ducklake_catalogs(&tables, &BTreeMap::new()).unwrap();
        body.tables = tables;
        body
    }

    pub fn assert_catalog_error(result: Result<Vec<Catalog>, PinError>, at: &str) {
        match result {
            Err(PinError::Catalog { location, .. }) => assert_eq!(location, at),
            other => panic!("expected a catalog error, got {other:?}"),
        }
    }

    /// Publishes `sealed` as the next manifest of `prod`.
    pub fn publish(store: &CatalogStore<'_>, sealed: &Sealed) {
        store
            .publish(&mergus_catalog::Publication {
                schema: Some(b"{}"),
                state: sealed.manifest_id().as_str().as_bytes(),
                manifest: sealed,
                moved_at: Timestamp::from_unix_nanos(0),
                clock: &RealClock::new(),
            })
            .unwrap();
    }

    /// A DuckLake catalog entry.
    pub fn catalog(location: &str, snapshot: &str) -> Catalog {
        Catalog {
            engine: "ducklake".to_owned(),
            location: location.to_owned(),
            data_path: None,
            snapshot_id: snapshot.to_owned(),
        }
    }

    /// A manifest whose `catalogs[]` misses a location, lists one twice, is at another
    /// snapshot or has a catalog without a table is never sealed.
    pub fn assert_never_sealed(good: MergusManifest) {
        let mut missing = good.clone();
        missing.catalogs.pop();
        let mut twice = good.clone();
        twice.catalogs.push(catalog("s3://lake/gold/", "7"));
        let mut other = good.clone();
        other.catalogs[0].snapshot_id = "8".to_owned();
        let mut extra = good;
        extra.catalogs.push(catalog("s3://empty/", "1"));
        for broken in [missing, twice, other, extra] {
            assert!(matches!(
                check_catalogs(&broken),
                Err(PinError::Catalog { .. })
            ));
            assert!(seal(broken, None).is_err());
        }
    }

    /// A storage that fails every read.
    pub struct Failing;

    impl StorageAdapter for Failing {
        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }

        fn write(&mut self, _: &str, _: WriteMode, _: BatchStream) -> Result<(), AdapterError> {
            Err(AdapterError::Storage("down".into()))
        }

        fn commit(&mut self) -> Result<VersionRef, AdapterError> {
            Err(AdapterError::Storage("down".into()))
        }

        fn discard(&mut self) -> Result<(), AdapterError> {
            Err(AdapterError::Storage("down".into()))
        }

        fn pin_recipe(&self, _: &str, _: &VersionRef) -> Result<PinRecipe, AdapterError> {
            Err(AdapterError::Storage("down".into()))
        }

        fn read_at(&self, _: &str, _: &VersionRef) -> Result<BatchStream, AdapterError> {
            Err(AdapterError::Storage("down".into()))
        }

        fn expire(&mut self, _: &Retention) -> Result<(), AdapterError> {
            Err(AdapterError::Storage("down".into()))
        }
    }
}

use support::{
    Failing, Lake, assert_catalog_error, assert_never_sealed, catalog, entry, publish, value,
    with_tables,
};

#[test]
fn mg_req_0249_manifest_alone_pins_every_table() {
    let gold = Lake::default();
    let external = Lake::default();
    for (version, value) in [("7", 70), ("8", 80)] {
        gold.put("gold.orders", version, value);
        gold.put("gold.customers", version, value + 1);
    }
    external.put("gold.rates", "41", 410);
    external.put("gold.rates", "42", 420);
    let tables = vec![
        entry(&gold, "orders", "s3://lake/gold/", "7", "7"),
        entry(&gold, "customers", "s3://lake/gold/", "7", "5"),
        entry(&external, "rates", "s3://other/lake/", "41", "41"),
    ];
    let sealed = seal(with_tables('1', tables), None).unwrap();

    // A reader has only the bytes of the manifest and an adapter per location.
    let read: MergusManifest = serde_json::from_slice(sealed.bytes()).unwrap();
    check_catalogs(&read).unwrap();
    let mut values = BTreeMap::new();
    for table in &read.tables {
        let lake = if table.location == "s3://lake/gold/" {
            &gold
        } else {
            &external
        };
        let version = VersionRef::new(table.pin.snapshot_id.clone().unwrap());
        // The pin is what the recipe of the adapter says of that table and version.
        let recipe = lake.pin_recipe(&table.physical, &version).unwrap();
        assert_eq!(pin(&recipe).unwrap(), table.pin);
        let stream = lake.read_at(&table.physical, &version).unwrap();
        values.insert(table.name.clone(), value(stream));
    }
    let expected = [("customers", 71), ("orders", 70), ("rates", 410)];
    assert_eq!(
        values,
        expected
            .map(|(name, value)| (name.to_owned(), value))
            .into()
    );
    for table in &read.tables {
        assert_eq!(table.pin.kind, PinKind::DucklakeSnapshot);
        assert_eq!(table.pin.snapshot_id, table.data_version);
    }
}

#[test]
fn mg_req_0249_a_recipe_other_than_mg_req_0298_is_refused() {
    let refused = [
        r#"{"format":"iceberg","table":"t","version":"1"}"#,
        r#"{"format":"ducklake","location":"s3://x","table":"t","version":"1"}"#,
        r#"{"format":"ducklake","table":"t","version":1}"#,
        r#"{"table":"t","format":"ducklake","version":"1"}"#,
        r#"{"format":"ducklake","table":"t","version":""}"#,
        r#"{"format":"ducklake","table":"t","version":"1a"}"#,
    ];
    for recipe in refused {
        let error = pin(&PinRecipe::new(recipe)).unwrap_err();
        assert!(matches!(error, PinError::Recipe { .. }), "{recipe}");
    }
}

#[test]
fn mg_req_0258_one_snapshot_per_ducklake_catalog() {
    let lake = Lake::default();
    let mut connect = entry(&lake, "rates", "s3://other/lake/", "41", "40");
    connect.level = TableLevel::AExt;
    let tables = vec![
        entry(&lake, "orders", "s3://lake/gold/", "7", "7"),
        entry(&lake, "customers", "s3://lake/gold/", "7", "3"),
        connect,
    ];
    let catalogs = ducklake_catalogs(&tables, &BTreeMap::new()).unwrap();
    assert_eq!(
        catalogs,
        vec![
            catalog("s3://lake/gold/", "7"),
            catalog("s3://other/lake/", "41")
        ]
    );
    // MG-REQ-0254.8: a catalog's `data_path` is the one given for its location.
    let data_paths = BTreeMap::from([("s3://lake/gold/".to_owned(), "s3://lake/data/".to_owned())]);
    let with_data = ducklake_catalogs(&tables, &data_paths).unwrap();
    assert_eq!(with_data[0].data_path.as_deref(), Some("s3://lake/data/"));
    assert_eq!(with_data[1].data_path, None);
    let good = with_tables('1', tables.clone());
    check_catalogs(&good).unwrap();
    seal(good.clone(), None).unwrap();

    // Two tables of one catalog at different snapshots.
    let mut split = tables.clone();
    split[1] = entry(&lake, "customers", "s3://lake/gold/", "8", "8");
    assert_catalog_error(
        ducklake_catalogs(&split, &BTreeMap::new()),
        "s3://lake/gold/",
    );

    // A data token newer than the catalog's snapshot.
    let mut newer = tables.clone();
    newer[0].data_token = Some("10".to_owned());
    assert_catalog_error(
        ducklake_catalogs(&newer, &BTreeMap::new()),
        "s3://lake/gold/",
    );

    assert_never_sealed(good);
}

#[test]
fn mg_req_0252_expired_version_fails_typed() {
    let lake = Lake::default();
    lake.put("gold.orders", "7", 70);
    lake.put("gold.orders", "8", 80);
    let files = SimFileSystem::new();
    let store = CatalogStore::local(&files, std::path::Path::new("/gold"));
    let first = seal(manifest(&manifest_id('1'), None), None).unwrap();
    publish(&store, &first);
    let mut body = manifest(&manifest_id('2'), Some(first.manifest_id()));
    body.state_document_id.snapshot = "8".to_owned();
    body.tables[0] = entry(&lake, "orders", "s3://lake/gold/", "8", "8");
    body.catalogs[0].snapshot_id = "8".to_owned();
    let second = seal(body, Some(first.hash())).unwrap();
    publish(&store, &second);

    let read =
        |version: &str| store.read_pinned(&lake, "prod", "gold.orders", &VersionRef::new(version));
    assert_eq!(value(read("7").unwrap()), 70);
    assert_eq!(value(read("8").unwrap()), 80);

    // Snapshot 7, pinned by the first manifest, expires: the read fails, never returns 8.
    lake.drop_version("7");
    let error = read("7").err().unwrap();
    assert!(
        matches!(&error, ReadError::Expired { table, version } if table == "gold.orders" && version == "7")
    );
    assert_eq!(error.code(), Some("MG-0204"));
    let message = error.to_string();
    assert!(
        message.contains("gold.orders") && message.contains("`7`"),
        "{message}"
    );

    // Snapshot 9 was never pinned and the store does not hold it.
    let error = read("9").err().unwrap();
    assert!(
        matches!(&error, ReadError::NeverExisted { table, version } if table == "gold.orders" && version == "9")
    );
    assert_eq!(error.code(), Some("MG-0205"));
    assert!(error.to_string().contains("`9`"));
}

#[test]
fn mg_req_0252_other_storage_failures_pass_through() {
    let objects = objects();
    let empty = CatalogStore::object(&objects, "lake");
    let error = empty
        .read_pinned(&Failing, "prod", "gold.orders", &VersionRef::new("7"))
        .err()
        .unwrap();
    assert!(matches!(error, ReadError::Adapter(_)));
    assert_eq!(error.code(), None);
}
