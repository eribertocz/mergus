//! The manifest validates against its schema, and its formats are checked (MG-REQ-0253).

#[cfg(test)]
mod common;

use std::path::Path;

use common::{manifest, manifest_id, table};
use mergus_catalog::{ManifestId, seal};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind, TableLevel};
use mergus_contracts::{Contract, Schema, validate_manifest};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, Random};
use mergus_sim::SimRandom;
use serde_json::Value;

/// The helpers of the test.
#[cfg(test)]
mod support {
    use super::*;

    /// A `Random` that draws only zeros.
    pub struct Zeros;

    impl Random for Zeros {
        fn next_u64(&self) -> u64 {
            0
        }

        fn fill(&self, bytes: &mut [u8]) {
            bytes.fill(0);
        }
    }

    pub fn examples(kind: &str) -> Vec<(String, Value)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schemas/mergus_manifest/v1")
            .join(kind);
        let fs = RealFileSystem;
        fs.list_dir(&dir)
            .unwrap()
            .into_iter()
            .map(|path| {
                let text = fs.read(&path).unwrap();
                (
                    path.display().to_string(),
                    serde_json::from_slice(&text).unwrap(),
                )
            })
            .collect()
    }

    /// Whether `value` is a manifest: it matches the schema, reads as the type and passes the
    /// format checks.
    pub fn accepted(value: &Value) -> bool {
        let schema = Schema::parse(MergusManifest::SCHEMA).unwrap();
        schema.validate(value).is_empty()
            && serde_json::from_value::<MergusManifest>(value.clone())
                .is_ok_and(|manifest| validate_manifest(&manifest).is_ok())
    }
}

use support::{Zeros, accepted, examples};

#[test]
fn mg_req_0253_manifest_validates_against_schema() {
    assert_eq!(MergusManifest::NAME, "mergus_manifest");
    assert_eq!(MergusManifest::SEMANTIC_VERSION, "1.0.0");
    for (path, example) in examples("valid") {
        assert!(accepted(&example), "{path} is a manifest");
    }
    for (path, example) in examples("invalid") {
        assert!(!accepted(&example), "{path} is not a manifest");
    }

    let id = ManifestId::draw(&SimRandom::new(7));
    assert_eq!(id.as_str().len(), 32);
    assert_eq!(ManifestId::parse(id.as_str()), Some(id.clone()));
    let zero = ManifestId::draw(&Zeros);
    assert_ne!(zero.as_str(), "0".repeat(32), "never all zero");
    assert_eq!(ManifestId::parse(&"0".repeat(32)), None);
    assert_eq!(ManifestId::parse(&"A".repeat(32)), None);

    let sealed = seal(manifest(&id, None), None).unwrap();
    let written: Value = serde_json::from_slice(sealed.bytes()).unwrap();
    assert!(accepted(&written), "a sealed manifest is valid");
    assert!(
        !sealed.bytes().windows(4).any(|w| w == b"null"),
        "no member is null"
    );
}

#[test]
fn mg_req_0253_manifest_formats_are_checked() {
    let id = manifest_id('e');
    let mut pin_member = manifest(&id, None);
    pin_member.tables[0].pin.files = Some(vec!["a.parquet".to_owned()]);
    let mut missing_member = manifest(&id, None);
    missing_member.tables[0].pin.kind = PinKind::DeltaVersion;
    let mut time = manifest(&id, None);
    time.published_at = "2026-11-29T12:00:00Z".to_owned();
    let mut version = manifest(&id, None);
    version.tables[0].data_version = Some("v7".to_owned());
    let mut token = manifest(&id, None);
    token.tables[0].data_token = Some("etag".to_owned());
    let mut duration = manifest(&id, None);
    duration.tables[0].freshness.fresh = Some("1w".to_owned());
    let mut count = manifest(&id, None);
    count.tables[0].quality.failed = -1;
    let mut run = manifest(&id, None);
    run.run_id = "0".repeat(32);
    for (what, broken) in [
        ("a pin member of another kind", pin_member),
        ("a missing pin member", missing_member),
        ("a time without milliseconds", time),
        ("a version that is not digits", version),
        ("a level-A data token that is not a version", token),
        ("a duration in weeks", duration),
        ("a negative count", count),
        ("an all-zero run id", run),
    ] {
        assert!(seal(broken, None).is_err(), "{what} is refused");
    }

    let mut parquet = table();
    parquet.level = TableLevel::CPlus;
    parquet.data_version = None;
    parquet.data_token = Some("etag-3".to_owned());
    parquet.pin.kind = PinKind::ParquetFiles;
    parquet.pin.snapshot_id = None;
    parquet.pin.files = Some(vec!["2026/part-0.parquet".to_owned()]);
    let mut valid = manifest(&manifest_id('d'), Some(&id));
    valid.tables.push(parquet);
    let first = seal(manifest(&id, None), None).unwrap();
    assert!(seal(valid, Some(first.hash())).is_ok());
}
