//! MG-REQ-0733.4: a `source` trigger asks the source for the largest value of each
//! `incremental` column and compares it with the table's last `watermark_after`.

use std::path::Path;

use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseLocation, SqlText, sql};
use mergus_source::{AttachedSource, DatabaseEngine, DeclaredTable, EngineIdentity, has_newer};

#[cfg(test)]
fn source(rows: &str) -> AttachedSource {
    let database = RealDatabase::new(Path::new("/nonexistent"));
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    for statement in [
        sql!("ATTACH ':memory:' AS erp"),
        sql!("CREATE TABLE erp.orders (id INTEGER, updated TIMESTAMP)"),
        SqlText::external(rows),
    ] {
        if !statement.as_str().is_empty() {
            connection.execute(&statement, &[]).unwrap();
        }
    }
    AttachedSource {
        connection,
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.0".to_owned(),
        },
    }
}

#[cfg(test)]
fn orders(incremental: Option<&str>) -> DeclaredTable {
    DeclaredTable {
        name: "orders".to_owned(),
        raw_name: "orders".to_owned(),
        key: vec!["id".to_owned()],
        incremental: incremental.map(str::to_owned),
    }
}

#[test]
fn mg_req_0733_largest_incremental_value_against_the_watermark() {
    let mut attached = source(
        "INSERT INTO erp.orders VALUES (1, TIMESTAMP '2027-01-15 07:00:00'), \
         (2, TIMESTAMP '2027-01-15 08:00:00')",
    );
    let table = orders(Some("updated"));
    assert!(has_newer(&mut attached, &table, Some("2027-01-15 07:30:00")).unwrap());
    assert!(!has_newer(&mut attached, &table, Some("2027-01-15 08:00:00")).unwrap());
    assert!(has_newer(&mut attached, &table, None).unwrap());
    assert!(!has_newer(&mut attached, &orders(None), None).unwrap());
    let mut empty = source("");
    assert!(!has_newer(&mut empty, &table, None).unwrap());
    assert!(!has_newer(&mut empty, &table, Some("2027-01-15 08:00:00")).unwrap());
}
