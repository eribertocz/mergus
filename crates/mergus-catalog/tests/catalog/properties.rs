//! MG-REQ-0157: what the catalog writes, it reads back equal.

#![cfg(test)]

use std::path::Path;

use mergus_catalog::{
    CatalogStore, DocumentKind, Lease, LeaseFound, LogicalType, ManifestId, Pending, Rollback,
    TimePrecision, document_id, encode, logical_type, marker, parse_marker, parse_rfc3339, rfc3339,
};
use mergus_contracts::canonical_json;
use mergus_ports::Timestamp;
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};
use proptest::prelude::*;
use serde_json::{Value, json};

/// The milliseconds of `9999-12-31T23:59:59.999Z`, the last time RFC 3339 writes.
const LAST_MILLI: i64 = 253_402_300_799_999;

/// The milliseconds of `0000-01-01T00:00:00.000Z`, the first one.
const FIRST_MILLI: i64 = -62_167_219_200_000;

/// Times at a whole millisecond, as the documents hold them.
fn times() -> impl Strategy<Value = Timestamp> {
    (FIRST_MILLI..=LAST_MILLI)
        .prop_map(|millis| Timestamp::from_unix_nanos(i128::from(millis) * 1_000_000))
}

/// Identifiers of manifests.
fn manifest_ids() -> impl Strategy<Value = ManifestId> {
    "[0-9a-f]{31}[1-9a-f]".prop_map(|text| ManifestId::parse(&text).unwrap())
}

/// The bytes a percent-encoded `text` stands for.
fn decoded(text: &str) -> Vec<u8> {
    let mut bytes = text.bytes();
    let mut out = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digits = [bytes.next().unwrap(), bytes.next().unwrap()];
            let digits = std::str::from_utf8(&digits).unwrap();
            out.push(u8::from_str_radix(digits, 16).unwrap());
        } else {
            out.push(byte);
        }
    }
    out
}

/// Every logical type but `unsupported`.
fn logical_types() -> impl Strategy<Value = LogicalType> {
    use TimePrecision::{Ms, Ns, S, Us};
    let scalar = prop_oneof![
        proptest::sample::select(vec![
            LogicalType::Boolean,
            LogicalType::Text,
            LogicalType::Date,
            LogicalType::Time,
            LogicalType::Interval,
            LogicalType::Binary,
            LogicalType::Uuid,
            LogicalType::Float { bits: 32 },
            LogicalType::Float { bits: 64 },
        ]),
        (
            proptest::sample::select(vec![8_u8, 16, 32, 64, 128]),
            any::<bool>()
        )
            .prop_map(|(bits, signed)| LogicalType::Integer { bits, signed }),
        (1_u8..=38)
            .prop_flat_map(|precision| (Just(precision), 0..=precision))
            .prop_map(|(precision, scale)| LogicalType::Decimal { precision, scale }),
        proptest::sample::select(vec![(S, false), (Ms, false), (Us, false), (Ns, false)])
            .prop_map(|(precision, with_time_zone)| timestamp(precision, with_time_zone)),
        Just(timestamp(Us, true)),
    ];
    scalar.prop_recursive(3, 4, 1, |inner| {
        inner.prop_map(|element| LogicalType::List(Box::new(element)))
    })
}

fn timestamp(precision: TimePrecision, with_time_zone: bool) -> LogicalType {
    LogicalType::Timestamp {
        precision,
        with_time_zone,
    }
}

/// The storage type whose logical type `written`, a type of `catalog_schema`, is.
fn storage(written: &Value) -> String {
    let text = |key: &str| written[key].as_str().unwrap_or_default();
    match text("kind") {
        "list" => format!("{}[]", storage(&written["element"])),
        "decimal" => format!("DECIMAL({},{})", written["precision"], written["scale"]),
        "float" if written["bits"] == 32 => "FLOAT".to_owned(),
        "float" => "DOUBLE".to_owned(),
        "integer" => {
            let sign = if written["signed"] == true { "" } else { "U" };
            let size = match written["bits"].as_u64() {
                Some(8) => "TINYINT",
                Some(16) => "SMALLINT",
                Some(32) => "INTEGER",
                Some(64) => "BIGINT",
                _ => "HUGEINT",
            };
            format!("{sign}{size}")
        }
        "timestamp" if written["with_time_zone"] == true => "TIMESTAMPTZ".to_owned(),
        "timestamp" => match text("precision") {
            "us" => "TIMESTAMP".to_owned(),
            precision => format!("TIMESTAMP_{precision}"),
        },
        "text" => "VARCHAR".to_owned(),
        "binary" => "BLOB".to_owned(),
        simple => simple.to_owned(),
    }
}

fn clock() -> SimClock {
    SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default())
}

proptest! {
    #[test]
    fn mg_req_0157_manifest_ids_round_trip(id in manifest_ids()) {
        prop_assert_eq!(ManifestId::parse(id.as_str()), Some(id.clone()));
        prop_assert_eq!(ManifestId::parse(&id.to_string()), Some(id));
    }

    #[test]
    fn mg_req_0157_times_round_trip(time in times()) {
        prop_assert_eq!(parse_rfc3339(&rfc3339(time)), Some(time));
    }

    #[test]
    fn mg_req_0157_path_parts_round_trip(value in any::<String>()) {
        let written = encode(&value);
        prop_assert!(!written.contains(['/', '.', '\\', ':']));
        prop_assert_eq!(decoded(&written), value.as_bytes());
    }

    #[test]
    fn mg_req_0157_state_markers_round_trip(version in 1_u32..) {
        prop_assert_eq!(parse_marker(&marker(version)), Some(version));
    }

    #[test]
    fn mg_req_0157_logical_types_round_trip(logical in logical_types()) {
        prop_assert_eq!(logical_type(&storage(&logical.to_json())), logical);
    }

    #[test]
    fn mg_req_0157_pending_records_round_trip(
        run_id in "[a-z0-9-]{1,36}",
        manifest in proptest::option::of(manifest_ids()),
        tables in proptest::collection::vec(any::<String>(), 0..5),
    ) {
        let fs = SimFileSystem::new();
        let store = CatalogStore::local(&fs, Path::new("/gold"));
        let record = Pending::new(&run_id, manifest.as_ref(), tables);
        store.write_pending("prod", &record).unwrap();
        prop_assert_eq!(store.read_pending("prod", &run_id).unwrap(), Some(record.clone()));
        prop_assert_eq!(store.pending("prod").unwrap(), vec![record]);
    }

    #[test]
    fn mg_req_0157_leases_round_trip(
        texts in proptest::array::uniform4(any::<String>()),
        pid in any::<u32>(),
        acquired_at in times(),
        expires_at in times(),
    ) {
        let fs = SimFileSystem::new();
        let store = CatalogStore::local(&fs, Path::new("/gold"));
        let [run_id, command, host, project] = texts;
        let lease = Lease { run_id, command, host, project, pid, acquired_at, expires_at };
        let version = store.write_lease(&clock(), "prod", None, &lease).unwrap().unwrap();
        prop_assert_eq!(
            store.read_lease(&clock(), "prod").unwrap(),
            LeaseFound::Held(lease, version)
        );
    }

    /// The bytes of a manifest and of the documents of the catalog are kept as they are.
    #[test]
    fn mg_req_0157_stored_documents_round_trip(
        id in manifest_ids(),
        schema in proptest::collection::vec(any::<u8>(), 0..64),
        state in proptest::collection::vec(any::<u8>(), 0..64),
        snapshot in "[0-9]{1,18}",
    ) {
        let fs = SimFileSystem::new();
        let store = CatalogStore::local(&fs, Path::new("/gold"));
        let document = document_id("ducklake", "prod", &snapshot).unwrap();
        store.write_manifest(&id, &state).unwrap();
        store.write_document(DocumentKind::Schema, &document, &schema).unwrap();
        store.write_document(DocumentKind::State, &document, &state).unwrap();
        prop_assert_eq!(&store.read_manifest(&id).unwrap(), &state);
        prop_assert_eq!(store.read_document(DocumentKind::Schema, &document).unwrap(), schema);
        prop_assert_eq!(store.read_document(DocumentKind::State, &document).unwrap(), state);
    }

    /// A rollback writes a withdrawn marker and a pointer, which read back as it gave them.
    #[test]
    fn mg_req_0157_withdrawals_and_pointers_round_trip(
        ids in proptest::collection::btree_set(manifest_ids(), 2),
        reason in any::<String>(),
        at in times(),
    ) {
        let fs = SimFileSystem::new();
        let store = CatalogStore::local(&fs, Path::new("/gold"));
        let clock = clock();
        let ids: Vec<ManifestId> = ids.into_iter().collect();
        let (target, current) = (&ids[0], &ids[1]);
        store.write_manifest(target, b"{}").unwrap();
        let latest = json!({ "manifest_id": current.as_str(), "moved_at": rfc3339(at) });
        fs_write(&fs, "/gold/catalog/envs/prod/latest", &canonical_json(&latest));
        store
            .roll_back(&Rollback {
                environment: "prod",
                current,
                target,
                withdrawn: std::slice::from_ref(current),
                reason: &reason,
                at,
                clock: &clock,
            })
            .unwrap();
        let latest = store.latest("prod").unwrap();
        prop_assert_eq!(latest.as_ref(), Some(target));
        let withdrawal = store.withdrawal("prod", current).unwrap().unwrap();
        prop_assert_eq!(&withdrawal.manifest_id, current);
        prop_assert_eq!(&withdrawal.replaced_by, target);
        prop_assert_eq!(withdrawal.reason, reason);
        prop_assert_eq!(parse_rfc3339(&withdrawal.withdrawn_at), Some(at));
    }
}

fn fs_write(files: &SimFileSystem, path: &str, text: &str) {
    use mergus_ports::FileSystem as _;
    let path = Path::new(path);
    files.create_dir_all(path.parent().unwrap()).unwrap();
    files.write(path, text.as_bytes()).unwrap();
}
