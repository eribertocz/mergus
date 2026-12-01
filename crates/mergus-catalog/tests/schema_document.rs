//! The `catalog_schema` document: identity, type mapping, nullability and copied hashes.

use mergus_catalog::{
    DocumentError, EngineVersion, LogicalType, SchemaColumn, SchemaRelation, TimePrecision,
    catalog_schema, copy_hash, document_id, logical_type,
};
use mergus_contracts::hash::sha256_hex;
use mergus_contracts::names::{MENURA_CATALOG_CONTRACT_VERSION, MENURA_CATALOG_SCHEMA};
use serde_json::{Value, json};

fn engine() -> EngineVersion {
    EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    }
}

fn column(name: &str, storage_type: &str) -> SchemaColumn {
    SchemaColumn {
        name: name.to_owned(),
        storage_type: storage_type.to_owned(),
    }
}

fn relation(columns: Vec<SchemaColumn>, not_null: &[&str]) -> SchemaRelation {
    SchemaRelation {
        source: "orders".to_owned(),
        columns,
        not_null: not_null.iter().map(|name| (*name).to_owned()).collect(),
    }
}

/// `document_id` is `{origin, snapshot}`: `origin` is `<engine>:<environment>` and `snapshot`
/// the storage version where the data was last written; another snapshot is another identity.
#[test]
fn mg_req_0211_document_id_is_origin_and_storage_snapshot() {
    let id = document_id("ducklake", "prod", "42").unwrap();
    assert_eq!(id.origin, "ducklake:prod");
    assert_eq!(id.snapshot, "42");
    assert_ne!(id, document_id("ducklake", "prod", "43").unwrap());
    assert_ne!(id, document_id("ducklake", "dev", "42").unwrap());

    let schema = catalog_schema(&id, &engine(), &[]);
    assert_eq!(
        schema.document["document_id"],
        json!({"origin": "ducklake:prod", "snapshot": "42"})
    );
    assert_eq!(schema.document["contract"], MENURA_CATALOG_SCHEMA);
    assert_eq!(
        schema.document["contract_version"],
        MENURA_CATALOG_CONTRACT_VERSION
    );
    assert_eq!(
        schema.document["engine"],
        json!({"name": "duckdb", "version": "1.4.2"})
    );

    assert!(matches!(
        document_id("ducklake", "prøve", "42"),
        Err(DocumentError::NonAsciiOrigin { .. })
    ));
    assert!(matches!(
        document_id("ducklake", "prod", ""),
        Err(DocumentError::EmptySnapshot)
    ));
}

/// `definition_hash` and `model_hash` are copied byte for byte from Menura's documents, never
/// computed or normalized by Mergus.
#[test]
fn mg_req_0214_menura_hashes_copied_verbatim() {
    let model_hash = "0f".repeat(32);
    let integrity_checks = json!({"model_hash": model_hash, "checks": []});
    assert_eq!(
        copy_hash(&integrity_checks, "model_hash").unwrap(),
        model_hash
    );

    // Even a value Mergus would compute otherwise is copied as Menura wrote it.
    let unusual = "ABCDEF".to_owned();
    let check = json!({"definition_hash": unusual});
    let copied = copy_hash(&check, "definition_hash").unwrap();
    assert_eq!(copied, unusual);
    assert_ne!(copied, sha256_hex(unusual.as_bytes()));

    assert!(matches!(
        copy_hash(&json!({}), "model_hash"),
        Err(DocumentError::MissingHash { field }) if field == "model_hash"
    ));
    assert!(matches!(
        copy_hash(&json!({"model_hash": 7}), "model_hash"),
        Err(DocumentError::MissingHash { .. })
    ));
}

/// Every row of the table of MG-REQ-0215, and `unsupported` for any other type.
#[test]
fn mg_req_0215_type_mapping_table() {
    let integer = |bits, signed| LogicalType::Integer { bits, signed };
    let cases = [
        ("TINYINT", integer(8, true)),
        ("SMALLINT", integer(16, true)),
        ("INTEGER", integer(32, true)),
        ("BIGINT", integer(64, true)),
        ("HUGEINT", integer(128, true)),
        ("UTINYINT", integer(8, false)),
        ("USMALLINT", integer(16, false)),
        ("UINTEGER", integer(32, false)),
        ("UBIGINT", integer(64, false)),
        ("UHUGEINT", integer(128, false)),
        (
            "DECIMAL(18,2)",
            LogicalType::Decimal {
                precision: 18,
                scale: 2,
            },
        ),
        ("FLOAT", LogicalType::Float { bits: 32 }),
        ("DOUBLE", LogicalType::Float { bits: 64 }),
        ("VARCHAR", LogicalType::Text),
        ("BLOB", LogicalType::Binary),
        ("UUID", LogicalType::Uuid),
        ("BOOLEAN", LogicalType::Boolean),
        ("DATE", LogicalType::Date),
        ("TIME", LogicalType::Time),
        ("INTERVAL", LogicalType::Interval),
        ("TIMESTAMP", timestamp(TimePrecision::Us, false)),
        ("TIMESTAMP_S", timestamp(TimePrecision::S, false)),
        ("TIMESTAMP_MS", timestamp(TimePrecision::Ms, false)),
        ("TIMESTAMP_NS", timestamp(TimePrecision::Ns, false)),
        ("TIMESTAMPTZ", timestamp(TimePrecision::Us, true)),
        (
            "TIMESTAMP WITH TIME ZONE",
            timestamp(TimePrecision::Us, true),
        ),
        ("INTEGER[]", LogicalType::List(Box::new(integer(32, true)))),
        (
            "LIST(VARCHAR)",
            LogicalType::List(Box::new(LogicalType::Text)),
        ),
        ("JSON", LogicalType::Unsupported),
        ("STRUCT(a INTEGER)", LogicalType::Unsupported),
        ("MAP(VARCHAR, INTEGER)", LogicalType::Unsupported),
        ("JSON[]", LogicalType::Unsupported),
        ("DECIMAL(40,2)", LogicalType::Unsupported),
        ("DECIMAL(4,5)", LogicalType::Unsupported),
    ];
    for (storage, expected) in cases {
        assert_eq!(logical_type(storage), expected, "{storage}");
    }

    assert_eq!(
        logical_type("DECIMAL(18,2)").to_json(),
        json!({"kind": "decimal", "precision": 18, "scale": 2})
    );
    assert_eq!(
        logical_type("TIMESTAMPTZ").to_json(),
        json!({"kind": "timestamp", "precision": "us", "with_time_zone": true})
    );
    assert_eq!(
        logical_type("UBIGINT[]").to_json(),
        json!({"kind": "list", "element": {"kind": "integer", "bits": 64, "signed": false}})
    );

    // A gold model that uses an unsupported type gets the column and a warning.
    let id = document_id("ducklake", "prod", "1").unwrap();
    let schema = catalog_schema(
        &id,
        &engine(),
        &[relation(
            vec![column("id", "BIGINT"), column("payload", "JSON")],
            &[],
        )],
    );
    let columns = &schema.document["relations"][0]["columns"];
    assert_eq!(columns[1]["logical_type"], json!({"kind": "unsupported"}));
    assert_eq!(columns[1]["physical_type"], "JSON");
    assert_eq!(schema.warnings.len(), 1);
    assert_eq!(schema.warnings[0].relation, "orders");
    assert_eq!(schema.warnings[0].column, "payload");
    assert_eq!(schema.warnings[0].storage_type, "JSON");
}

fn timestamp(precision: TimePrecision, with_time_zone: bool) -> LogicalType {
    LogicalType::Timestamp {
        precision,
        with_time_zone,
    }
}

/// `nullable` is `false` only for the columns that a blocking `not_null` test names, which
/// the caller resolves; every other column is `true`.
#[test]
fn mg_req_0216_not_null_enforced_when_declared() {
    let id = document_id("ducklake", "prod", "1").unwrap();
    let relations = [relation(
        vec![
            column("id", "BIGINT"),
            column("amount", "DOUBLE"),
            column("note", "VARCHAR"),
        ],
        &["id", "amount"],
    )];
    let schema = catalog_schema(&id, &engine(), &relations);
    let nullable: Vec<&Value> = schema.document["relations"][0]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|column| &column["nullable"])
        .collect();
    assert_eq!(nullable, [&json!(false), &json!(false), &json!(true)]);

    // Without a blocking test, even a column that is never null in the data stays nullable.
    let open = [relation(vec![column("id", "BIGINT")], &[])];
    let schema = catalog_schema(&id, &engine(), &open);
    assert_eq!(
        schema.document["relations"][0]["columns"][0]["nullable"],
        json!(true)
    );
}
