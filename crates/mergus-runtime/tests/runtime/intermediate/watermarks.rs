//! MG-REQ-0740.2: the last `watermark_after` of each raw table, read from a real ops zone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, Timestamp};
use mergus_runtime::{
    CatalogSecrets, LoadMode, LoadRecord, LoadResult, TriggerCheck, Zone, last_watermarks,
    open_ops, record_load, zone_storage,
};
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimKeychain};

use super::store::Store;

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
        load("whole", 1, None),
        load("other", 3, Some("not asked")),
    ] {
        record_load(&mut ops, &record).unwrap();
    }
}

#[test]
fn mg_req_0740_the_last_watermark_of_each_raw_table() {
    let Some(store) = Store::new() else {
        return;
    };
    let folder = store.dir.join("ops");
    RealFileSystem.create_dir_all(&folder).unwrap();
    let ops = folder.display().to_string();
    let toml = format!("name = \"sales\"\n[ops]\nprofile = \"local\"\nlocation = '{ops}'\n");
    store.write("project.toml", &toml);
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
    let reader = TriggerCheck {
        database: &store.database,
        files: &RealFileSystem,
        secrets: &secrets,
        root: &read.root,
        configuration: &read.configuration,
    };
    let key = |table: &str| ("erp".to_owned(), table.to_owned());
    let asked = BTreeSet::from(["sales", "stock", "whole", "never"].map(key));
    // Never committed: none.
    assert_eq!(last_watermarks(&reader, &asked).unwrap(), BTreeMap::new());

    record(&reader);
    let found = last_watermarks(&reader, &asked).unwrap();
    let expected = [("sales", "new"), ("stock", "7")];
    let expected = expected.map(|(table, value)| (key(table), value.to_owned()));
    assert_eq!(found, BTreeMap::from(expected));
}
