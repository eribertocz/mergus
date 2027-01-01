//! What a message about the SQL of a step never shows.

use mergus_contracts::Text;
use std::sync::Arc;
use std::time::Duration;

use arrow::datatypes::Schema;
use mergus_load::SqlCatalog;
use mergus_ports::{DuckLakeCatalog, PostgresSource, SqlText};
use mergus_sim::{DatabaseFaults, SimDatabase, SimFileSystem};

use super::{InPlace, InPlacePostgres, SqlWork, replace_word};

/// `message` as a work over `catalogs` that reads `in_place` reports it.
fn redacted(catalogs: Vec<SqlCatalog>, in_place: InPlace, message: &str) -> String {
    redacted_text(catalogs, in_place, &Text::verbatim(message))
}

/// [`redacted`], for a message with variables.
fn redacted_text(catalogs: Vec<SqlCatalog>, in_place: InPlace, message: &Text) -> String {
    let database = SimDatabase::new(0, DatabaseFaults::default());
    let files = SimFileSystem::new();
    let work = SqlWork {
        database: &database,
        files: &files,
        sql: SqlText::default(),
        shaped: None,
        path: None,
        personal: false,
        reads: Vec::new(),
        inputs: Vec::new(),
        catalogs,
        in_place,
        output: Arc::new(Schema::empty()),
    };
    work.redact(message).to_string()
}

#[test]
fn a_query_over_a_postgres_source_does_not_show_its_connection() {
    let connection = "postgresql://erp:hunter2@db.internal/erp";
    let source = PostgresSource {
        alias: "mergus_source_erp".to_owned(),
        connection: connection.to_owned(),
        max_connections: 1,
        query_timeout: Duration::from_secs(1),
    };
    let in_place = InPlace {
        postgres: vec![InPlacePostgres {
            source: "erp".to_owned(),
            postgres: source,
            shown: "`erp` (`{ secret = \"erp\" }`)".to_owned(),
        }],
        ..InPlace::default()
    };
    let message = format!("IO Error: Unable to connect to {connection}: timeout");
    assert_eq!(
        redacted(Vec::new(), in_place, &message),
        "IO Error: Unable to connect to `erp` (`{ secret = \"erp\" }`): timeout"
    );
}

#[test]
fn the_schema_raw_of_the_store_is_shown_as_raw() {
    let catalog = SqlCatalog {
        catalog: DuckLakeCatalog {
            alias: "mergus_store".to_owned(),
            metadata: "warehouse/catalog.sqlite".to_owned(),
            data_path: "data".to_owned(),
            encrypted: false,
            writer: None,
        },
        name: "warehouse/catalog.sqlite".to_owned(),
        snapshot: None,
    };
    let message = "Catalog Error: Table with name t does not exist in mergus_store.raw";
    assert_eq!(
        redacted(vec![catalog], InPlace::default(), message),
        "Catalog Error: Table with name t does not exist in raw"
    );
}

#[test]
fn mg_req_0532_only_a_catalog_not_attached_is_named_by_its_name() {
    let catalog = || SqlCatalog {
        catalog: DuckLakeCatalog {
            alias: "mergus_store".to_owned(),
            metadata: "sqlite:/p/catalog.sqlite".to_owned(),
            data_path: "data".to_owned(),
            encrypted: false,
            writer: None,
        },
        name: "warehouse/catalog.sqlite".to_owned(),
        snapshot: None,
    };
    let shown = |name: &'static str| {
        let message = Text::new("command-hint-use")
            .with("closest", "x")
            .with(name, "mergus_store.raw");
        redacted_text(vec![catalog()], InPlace::default(), &message)
    };
    assert_eq!(shown("closest"), "Use `raw`.");
    let message = Text::new("engine-duckdb-the-catalog").with(super::CATALOG, "mergus_store");
    let shown = redacted_text(vec![catalog()], InPlace::default(), &message);
    assert!(shown.contains("warehouse/catalog.sqlite"), "{shown}");
}

#[test]
fn an_alias_is_replaced_as_a_whole_word_only() {
    let alias = "mergus_source_erp";
    let message = "\"mergus_source_erp\".t, mergus_source_mergus_source_erp, mergus_source_erp2";
    assert_eq!(
        replace_word(message, alias, "erp"),
        "\"erp\".t, mergus_source_mergus_source_erp, mergus_source_erp2"
    );
    assert_eq!(replace_word("mergus_source_erp", alias, "erp"), "erp");
    assert_eq!(
        replace_word("é mergus_source_erpé", alias, "erp"),
        "é mergus_source_erpé"
    );
}
