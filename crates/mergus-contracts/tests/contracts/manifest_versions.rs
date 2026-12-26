//! MG-REQ-0220: a manifest of version 1 has the member `model_hash` and one of version 2 has not;
//! nothing else differs, and both are read as one type.

#![cfg(test)]

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::validate_manifest;
use serde_json::{Value, json};

/// The manifest of the valid fixture `first_manifest` of version 1, read again each time.
fn with_metrics() -> Value {
    serde_json::from_str(include_str!(
        "../../../../schemas/mergus_manifest/v1/valid/first_manifest.json"
    ))
    .unwrap()
}

/// Whether `document` is a manifest that Mergus writes and accepts.
fn is_valid(document: &Value) -> bool {
    let read: MergusManifest = serde_json::from_value(document.clone()).unwrap();
    // What is written is what was read, member by member.
    assert_eq!(&serde_json::to_value(&read).unwrap(), document);
    validate_manifest(&read).is_ok()
}

#[test]
fn mg_req_0220_manifest_without_metrics() {
    let first = with_metrics();
    assert!(is_valid(&first));

    let mut without = first.clone();
    without["contract_version"] = json!(2);
    without.as_object_mut().unwrap().remove("model_hash");
    assert!(is_valid(&without));

    // Each version has its own form, and no other.
    let mut hash_in_two = first.clone();
    hash_in_two["contract_version"] = json!(2);
    assert!(!is_valid(&hash_in_two));
    let mut no_hash_in_one = without.clone();
    no_hash_in_one["contract_version"] = json!(1);
    assert!(!is_valid(&no_hash_in_one));
    let mut later = without;
    later["contract_version"] = json!(3);
    assert!(!is_valid(&later));
}
