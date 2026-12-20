//! The manifest validates against its schema, and its formats are checked (MG-REQ-0253).

#[cfg(test)]
use crate::common;

use std::path::Path;

use common::{manifest, manifest_id, table};
use mergus_catalog::{ManifestId, manifest_hash, seal};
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
    assert_eq!(MergusManifest::SEMANTIC_VERSION, "1.4.0");
    let mut valid = Vec::new();
    for (path, example) in examples("valid") {
        assert!(accepted(&example), "{path} is a manifest");
        assert_eq!(
            Value::String(manifest_hash(&example).unwrap()),
            example["hash"],
            "{path} has the hash of its content"
        );
        valid.push((path, example));
    }
    let named = |end: &str| {
        &valid
            .iter()
            .find(|(path, _)| path.ends_with(end))
            .unwrap()
            .1
    };
    let (first, second) = (named("first_manifest.json"), named("with_predecessor.json"));
    assert!(first.get("previous_hash").is_none());
    assert_eq!(second["previous_manifest_id"], first["manifest_id"]);
    assert_eq!(second["previous_hash"], first["hash"]);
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

#[test]
fn mg_req_0253_level_and_pin_version_are_checked() {
    let id = manifest_id('f');
    let mut other_version = manifest(&id, None);
    other_version.tables[0].data_version = Some("8".to_owned());
    let mut versioned_c = manifest(&id, None);
    versioned_c.tables[0].level = TableLevel::C;
    let mut token_f = manifest(&id, None);
    token_f.tables[0].level = TableLevel::F;
    token_f.tables[0].data_version = None;
    token_f.tables[0].row_count = None;
    let mut rows_f = manifest(&id, None);
    rows_f.tables[0].level = TableLevel::F;
    rows_f.tables[0].data_version = None;
    rows_f.tables[0].data_token = None;
    let mut day = manifest(&id, None);
    day.readable_until = "2026-02-31T12:00:00.000Z".to_owned();
    for (what, broken) in [
        ("a data version the pin does not read", other_version),
        ("a data version at level C", versioned_c),
        ("a data token at level F", token_f),
        ("a row count at level F", rows_f),
        ("February 31", day),
    ] {
        assert!(seal(broken, None).is_err(), "{what} is refused");
    }
    let mut level_f = manifest(&id, None);
    level_f.tables[0].level = TableLevel::F;
    level_f.tables[0].data_version = None;
    level_f.tables[0].data_token = None;
    level_f.tables[0].row_count = None;
    assert!(
        seal(level_f, None).is_ok(),
        "a level-F entry without them is valid"
    );
}

#[test]
fn mg_req_1037_1_pii_member_is_checked() {
    use mergus_contracts::generated::mergus_manifest_v1::{PiiColumn, PiiColumnLabelsItem};
    let column = |name: &str, labels: &[PiiColumnLabelsItem]| PiiColumn {
        column: name.to_owned(),
        labels: labels.to_vec(),
    };
    let (pii, pseudonymized) = (PiiColumnLabelsItem::Pii, PiiColumnLabelsItem::Pseudonymized);
    let id = manifest_id('a');
    let labelled = |member: Vec<PiiColumn>| {
        let mut labelled = manifest(&id, None);
        labelled.tables[0].pii = Some(member);
        labelled
    };
    let valid = labelled(vec![
        column("email", &[pii]),
        column("tax_id", &[pseudonymized]),
    ]);
    let written: Value = serde_json::from_slice(seal(valid, None).unwrap().bytes()).unwrap();
    assert!(accepted(&written), "a sorted `pii` member is valid");
    assert_eq!(
        written["tables"][0]["pii"][1],
        serde_json::json!({ "column": "tax_id", "labels": ["pseudonymized"] })
    );
    for (what, broken) in [
        ("an empty member", vec![]),
        (
            "unsorted columns",
            vec![column("z", &[pii]), column("a", &[pii])],
        ),
        (
            "a column twice",
            vec![column("a", &[pii]), column("a", &[pii])],
        ),
        ("no label", vec![column("a", &[])]),
        ("unsorted labels", vec![column("a", &[pseudonymized, pii])]),
        ("a label twice", vec![column("a", &[pii, pii])]),
    ] {
        assert!(seal(labelled(broken), None).is_err(), "{what} is refused");
    }
}
