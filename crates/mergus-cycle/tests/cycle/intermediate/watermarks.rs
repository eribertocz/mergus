//! MG-REQ-0740.2: the last `watermark_after` of each raw table, read from a real ops zone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_load::{
    CatalogSecrets, LoadMode, LoadRecord, LoadResult, TriggerCheck, last_watermarks, open_ops,
    record_load,
};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimKeychain};

use super::store::Store;
use crate::run_cycle::fixture::ERP;

/// The load of `table` at `second` that reached `watermark`.
#[cfg(test)]
fn load(table: &str, second: i128, watermark: Option<&str>) -> LoadRecord {
    LoadRecord {
        load_id: second.to_string(),
        source: "erp".to_owned(),
        table: table.to_owned(),
        mode: LoadMode::Incremental,
        rows: 1,
        watermark_before: None,
        watermark_after: watermark.map(str::to_owned),
        started_at: Timestamp::from_unix_nanos(second * 1_000_000_000),
        duration_ms: 0,
        result: LoadResult::Ok,
        error_code: None,
        deletes_checked_at: None,
    }
}

/// A clock at the epoch.
#[cfg(test)]
fn clock() -> Arc<SimClock> {
    let start = Timestamp::from_unix_nanos(0);
    Arc::new(SimClock::new(1, start, ClockFaults::default()))
}

/// Records loads of four tables in the ops zone of `reader`.
#[cfg(test)]
fn record(reader: &TriggerCheck<'_>) {
    let zones = zone_storage(reader.configuration);
    let zone = zones.iter().find(|zone| zone.zone == Zone::Ops).unwrap();
    let opened = open_ops(
        reader.database,
        reader.files,
        zone,
        reader.root,
        None,
        clock(),
    );
    let mut ops = opened.unwrap();
    for record in [
        load("sales", 2, Some("new")),
        load("sales", 1, Some("old")),
        load("stock", 1, Some("7")),
        load("whole", 4, None),
        load("whole", 1, None),
        load("other", 3, Some("not asked")),
    ] {
        record_load(&mut ops, &record).unwrap();
    }
}

/// Gives `check` what reads the ops zone of a project, declared and never committed, whose source
/// `erp` has the tables `whole` and `fresh`, without a key; nothing without `ducklake`.
#[cfg(test)]
fn with_ops(check: impl FnOnce(&TriggerCheck<'_>)) {
    let Some(store) = Store::new() else {
        return;
    };
    let folder = store.dir.join("ops");
    RealFileSystem.create_dir_all(&folder).unwrap();
    let ops = folder.display().to_string();
    let toml = format!("name = \"sales\"\n[ops]\nprofile = \"local\"\nlocation = '{ops}'\n");
    store.write("project.toml", &toml);
    let source = format!("{ERP}\n[tables.whole]\n\n[tables.fresh]\n");
    store.write("sources/erp.toml", &source);
    let read = store.read();
    let (environment, keychain) = (
        SimEnvironment::new([] as [(&str, &str); 0], None),
        SimKeychain::new(),
    );
    let secrets = CatalogSecrets {
        environment: &environment,
        keychain: &keychain,
        clock: clock(),
        witness: None,
    };
    check(&TriggerCheck {
        database: &store.database,
        files: &RealFileSystem,
        secrets: &secrets,
        root: &read.root,
        configuration: &read.configuration,
    });
}

#[test]
fn mg_req_0740_the_last_watermark_of_each_raw_table() {
    with_ops(|reader| {
        let key = |table: &str| ("erp".to_owned(), table.to_owned());
        let asked = BTreeSet::from(["sales", "stock", "whole", "never"].map(key));
        // Never committed: none.
        assert_eq!(last_watermarks(reader, &asked).unwrap(), BTreeMap::new());

        record(reader);
        let found = last_watermarks(reader, &asked).unwrap();
        let expected = [("sales", "new"), ("stock", "7")];
        let expected = expected.map(|(table, value)| (key(table), value.to_owned()));
        assert_eq!(found, BTreeMap::from(expected));
    });
}

/// The token of a table without a key is its last load, and that of `sales`, which has one, its
/// last load with rows in raw, here none; a table never loaded has none, and a name the project
/// does not declare is not there (MG-REQ-0711.1).
#[test]
fn mg_req_1355_the_raw_tokens_of_a_real_registry() {
    with_ops(|reader| {
        record(reader);
        let asked = ["whole", "fresh", "sales", "unknown"].map(|table| format!("raw.erp__{table}"));
        let asked = BTreeSet::from(asked);
        let expected = [
            ("raw.erp__fresh".to_owned(), None),
            ("raw.erp__sales".to_owned(), None),
            ("raw.erp__whole".to_owned(), Some("4".to_owned())),
        ];
        assert_eq!(
            reader.raw_tokens(&[], &asked).unwrap(),
            BTreeMap::from(expected)
        );
    });
}
