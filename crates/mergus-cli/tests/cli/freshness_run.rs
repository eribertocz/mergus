//! MG-REQ-0259 and MG-REQ-0384 through the real binary: the manifest of a run says when the data of each table
//! it wrote was extracted and its target, and a table a later publication keeps stays at its
//! data, `stale` once it is older than its target. The test skips when Menura or the DuckDB
//! extensions are not available and `CI` is unset; in CI it fails instead.

use std::path::Path;

use arrow::array::AsArray;
use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::{HealthStatus, Table};
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, SqlText, sql};

use crate::new_rows_run::{can_publish, in_shop, orders_project, shop_source, succeeded};
use crate::support::{run, write};

/// The entry of `gold.sales.orders` in the current manifest of `root`, with its identifier.
#[cfg(test)]
fn orders(root: &Path) -> (String, Table) {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
    let id = catalog.latest("prod").unwrap().expect("a manifest");
    let bytes = catalog.read_manifest(&id).unwrap();
    let manifest: mergus_contracts::generated::mergus_manifest_v1::MergusManifest =
        serde_json::from_slice(&bytes).unwrap();
    let table = manifest.tables.into_iter();
    let mut found = table.filter(|table| table.name == "gold.sales.orders");
    (manifest.manifest_id, found.next().unwrap())
}

/// The text `sql` gives of the ops database of `root`, after `change` when there is one.
#[cfg(test)]
fn ops(root: &Path, change: Option<&SqlText>, sql: &SqlText) -> String {
    let database = RealDatabase::new(&root.join("cache"));
    let file = root.join(".mergus").join("ops").join("ops.duckdb");
    let mut connection = database.connect(&DatabaseLocation::File(file)).unwrap();
    if let Some(change) = change {
        connection.execute(change, &[]).unwrap();
    }
    let batches = connection.query_arrow(sql, &[]).unwrap();
    batches[0].column(0).as_string::<i32>().value(0).to_owned()
}

/// The newest load of `raw.shop__orders`, as the manifest writes a time.
const NEWEST: SqlText = sql!(
    "SELECT strftime(date_trunc('milliseconds', max(started_at)) \
                      AT TIME ZONE 'UTC', '%Y-%m-%dT%H:%M:%S.%gZ') FROM loads \
                      WHERE table_name = 'orders' AND status = 'succeeded'"
);

#[test]
fn mg_req_0259_a_publication_writes_the_freshness() {
    if !can_publish() {
        return;
    }
    let root = orders_project("freshness");
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10)",
        ],
    );
    let models = root.join("models");
    let sales = models.join("gold").join("sales").join("mergus.toml");
    write(&sales, "[orders]\nfresh = \"1 day 12 hours\"\n");
    write(&models.join("marks.sql"), "SELECT 1 AS mark");
    succeeded(&root);
    let (first, table) = orders(&root);
    let loaded = ops(&root, None, &NEWEST);
    assert_eq!(table.freshness.data_as_of.as_ref(), Some(&loaded));
    assert_eq!(table.freshness.fresh.as_deref(), Some("36h"));
    assert_eq!(table.health.status, HealthStatus::Healthy);

    // A new load that brings rows moves it.
    in_shop(&root, &["INSERT INTO orders VALUES (2, 20)"]);
    succeeded(&root);
    let (second, table) = orders(&root);
    let reloaded = ops(&root, None, &NEWEST);
    assert!(second != first && reloaded > loaded, "{reloaded}");
    assert_eq!(table.freshness.data_as_of.as_ref(), Some(&reloaded));

    // Two days later, a run that does not read the source publishes the table as it was: its
    // rows, and so its `data_as_of`, are the same, and it is older than its target.
    let aged = sql!("UPDATE loads SET started_at = started_at - INTERVAL 2 DAY");
    ops(&root, Some(&aged), &NEWEST);
    write(&models.join("marks.sql"), "SELECT 2 AS mark");
    write(&sales, "[orders]\nfresh = \"1d\"\n");
    let (events, code, stderr) = run(&root, &["marks"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let (third, table) = orders(&root);
    assert_ne!(third, second);
    assert_eq!(table.freshness.data_as_of, Some(reloaded));
    assert_eq!(table.freshness.fresh.as_deref(), Some("1d"));
    assert_eq!(table.health.status, HealthStatus::Stale);
}
