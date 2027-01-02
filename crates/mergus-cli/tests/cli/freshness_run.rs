//! MG-REQ-0259 and MG-REQ-0384 through the real binary: the manifest of a run says when the
//! data of each table it wrote was extracted and its target, and a table a later publication
//! keeps stays at its data, `stale` once it is older than its target. The test skips when Menura or the DuckDB
//! extensions are not available and `CI` is unset; in CI it fails instead.

use std::path::Path;

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_catalog::{CatalogStore, rfc3339};
use mergus_contracts::generated::mergus_manifest_v1::{HealthStatus, Table};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, SqlText, Timestamp, sql};
use mergus_sim::WrittenModel;

use crate::dev_raw_run::own;
use crate::new_rows_run::{can_publish, in_shop, orders_project, shop_source, succeeded};
use crate::support::{declare, operations_of, published_in, run, write};

/// The entry of `gold.sales.orders` in the current manifest of `prod` of `root`, with its
/// identifier.
#[cfg(test)]
fn orders(root: &Path) -> (String, Table) {
    orders_of(&published_in(root), "prod")
}

/// [`orders`] of the environment `name`, which publishes in `folder`.
#[cfg(test)]
fn orders_of(folder: &Path, name: &str) -> (String, Table) {
    let catalog = CatalogStore::local(&RealFileSystem, folder);
    let id = catalog.latest(name).unwrap().expect("a manifest");
    let bytes = catalog.read_manifest(&id).unwrap();
    let manifest: mergus_contracts::generated::mergus_manifest_v1::MergusManifest =
        serde_json::from_slice(&bytes).unwrap();
    let table = manifest.tables.into_iter();
    let mut found = table.filter(|table| table.name == "gold.sales.orders");
    (manifest.manifest_id, found.next().unwrap())
}

/// When the newest load of `raw.orders` started, as the manifest writes a time, from the
/// operations of `root`, after `change` when there is one.
#[cfg(test)]
fn newest(root: &Path, change: Option<&SqlText>) -> String {
    let mut connection = operations_of(root);
    if let Some(change) = change {
        connection.execute(change, &[]).unwrap();
    }
    let sql = sql!(
        "SELECT CAST(epoch_us(max(started_at::TIMESTAMP)) AS BIGINT) \
               FROM operations.main.loads \
               WHERE table_name = 'orders' AND status = 'succeeded'"
    );
    let batches = connection.query_arrow(&sql, &[]).unwrap();
    let micros = batches[0].column(0).as_primitive::<Int64Type>().value(0);
    rfc3339(Timestamp::from_unix_nanos(i128::from(micros) * 1_000))
}

/// A model that reads nothing.
#[cfg(test)]
fn marks() -> WrittenModel {
    WrittenModel::sql(
        "intermediate.marks",
        &[],
        &["mark: int32"],
        "SELECT 1 AS mark",
    )
}

/// Makes every load two days older.
const AGED: SqlText = sql!(
    "UPDATE operations.main.loads \
     SET started_at = strftime(started_at::TIMESTAMP - INTERVAL 2 DAY, '%Y-%m-%d %H:%M:%S.%f')"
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
    let models = root.join("code/models");
    let sales = models.join("mergus.toml");
    write(&sales, "[orders]\nfresh = \"1 day 12 hours\"\n");
    declare(&root, &[marks()]);
    succeeded(&root);
    let (first, table) = orders(&root);
    let loaded = newest(&root, None);
    assert_eq!(table.freshness.data_as_of.as_ref(), Some(&loaded));
    assert_eq!(table.freshness.fresh.as_deref(), Some("36h"));
    assert_eq!(table.health.status, HealthStatus::Healthy);

    // A new load that brings rows moves it.
    in_shop(&root, &["INSERT INTO orders VALUES (2, 20)"]);
    succeeded(&root);
    let (second, table) = orders(&root);
    let reloaded = newest(&root, None);
    assert!(second != first && reloaded > loaded, "{reloaded}");
    assert_eq!(table.freshness.data_as_of.as_ref(), Some(&reloaded));

    // Two days later, a run that does not read the source publishes the table as it was: its
    // rows, and so its `data_as_of`, are the same, and it is older than its target.
    newest(&root, Some(&AGED));
    write(&models.join("marks.sql"), "SELECT 2 AS mark");
    write(&sales, "[orders]\nfresh = \"1 day\"\n");
    let (events, code, stderr) = run(&root, &["intermediate.marks"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let (third, table) = orders(&root);
    assert_ne!(third, second);
    assert_eq!(table.freshness.data_as_of, Some(reloaded));
    assert_eq!(table.freshness.fresh.as_deref(), Some("1d"));
    assert_eq!(table.health.status, HealthStatus::Stale);
}

/// MG-REQ-1205.1: the loads of a `dev-*` environment are in the operations of the project, so
/// a run of it that loads nothing still finds its table in breach.
#[test]
fn mg_req_0732_a_dev_table_is_judged_with_an_earlier_load() {
    if !can_publish() {
        return;
    }
    let root = orders_project("freshness-dev");
    let toml = root.join("code/project.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str("\n[environments.dev-ana]\n");
    write(&toml, &text);
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            "INSERT INTO orders VALUES (1, 10)",
        ],
    );
    let models = root.join("code/models");
    let sales = models.join("mergus.toml");
    write(&sales, "[orders]\nfresh = \"1 day\"\n");
    declare(&root, &[marks()]);
    let published = |args: &[&str]| {
        let (events, code, stderr) = run(&root, args);
        assert_eq!(code, Some(0), "{events:?}\n{stderr}");
        orders_of(&own(&root).join("published"), "dev-ana")
    };
    let (first, table) = published(&["--env", "dev-ana"]);
    assert_eq!(table.health.status, HealthStatus::Healthy);
    assert_eq!(table.freshness.data_as_of, Some(newest(&root, None)));

    newest(&root, Some(&AGED));
    write(&models.join("marks.sql"), "SELECT 2 AS mark");
    let (second, table) = published(&["intermediate.marks", "--env", "dev-ana"]);
    assert_ne!(second, first);
    assert_eq!(table.health.status, HealthStatus::Stale);
    // Only this project's directory, whose name is the hash of a root no other test has.
    let cached = own(&root);
    RealFileSystem
        .remove_dir_all(cached.parent().unwrap())
        .unwrap();
}
