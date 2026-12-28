//! MG-REQ-0220: a manifest of version 1 has the member `model_hash` and one of version 2 has not;
//! nothing else differs, and both are read as one type.

#![cfg(test)]

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::{EmitError, validate_manifest};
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

/// What is wrong with the valid manifest `document` once `change` changed its first table.
fn refused(document: &str, change: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut document: Value = serde_json::from_str(document).unwrap();
    change(&mut document["tables"][0]);
    let read: MergusManifest = serde_json::from_value(document).unwrap();
    match validate_manifest(&read) {
        Ok(_) => Vec::new(),
        Err(EmitError::Invalid { violations, .. }) => {
            violations.iter().map(ToString::to_string).collect()
        }
        Err(error) => vec![error.to_string()],
    }
}

#[test]
fn mg_req_0253_7_each_member_of_a_table_has_its_form() {
    let first = include_str!("../../../../schemas/mergus_manifest/v1/valid/first_manifest.json");
    let refused = |change: fn(&mut Value)| refused(first, change);
    assert!(refused(|_| ()).is_empty());
    assert_eq!(
        refused(|table| table["row_count"] = json!(-1)),
        ["/tables/0/row_count: the value is not an integer from 0"]
    );
    let not_pinned = "/tables/0/data_version: the value is not the version its `pin` reads";
    assert_eq!(
        refused(|table| table["data_version"] = json!("41")),
        [not_pinned]
    );
}

#[test]
fn mg_req_1037_1_the_personal_columns_are_sorted_each_once() {
    let personal = include_str!("../../../../schemas/mergus_manifest/v1/valid/with_pii.json");
    let refused = |pii: Value| refused(personal, |table| table["pii"] = pii);
    let column = |name: &str| json!({"column": name, "labels": ["pii"]});
    assert!(refused(json!([column("email"), column("tax_id")])).is_empty());
    let unsorted = "/tables/0/pii: the columns are sorted by name, each once";
    for columns in [["tax_id", "email"], ["email", "email"]] {
        assert_eq!(refused(json!(columns.map(column))), [unsorted]);
    }
    assert_eq!(
        refused(json!([])),
        ["/tables/0/pii: `pii` is absent, never empty"]
    );
}

#[test]
fn mg_req_0253_2_a_pin_has_the_members_of_its_kind_and_no_other() {
    let first = include_str!("../../../../schemas/mergus_manifest/v1/valid/first_manifest.json");
    let refused = |pin: Value| {
        refused(first, |table| {
            table["pin"] = pin;
            table.as_object_mut().unwrap().remove("data_version");
        })
    };
    let has = |violations: Vec<String>, said: &str| {
        assert!(
            violations.iter().any(|it| it.contains(said)),
            "{violations:?}"
        );
    };
    has(
        refused(json!({"kind": "ducklake_snapshot"})),
        "/tables/0/pin: ",
    );
    let live = json!({"kind": "live", "snapshot_id": "1"});
    has(refused(live), "/tables/0/pin/snapshot_id: ");
}

#[test]
fn mg_req_0253_3_a_hash_has_64_lowercase_digits_of_base_16() {
    let mut document = with_metrics();
    for hash in [
        "sha256:abc".to_owned(),
        format!("sha256:{}", "A".repeat(64)),
    ] {
        document["previous_hash"] = json!(hash);
        let read: MergusManifest = serde_json::from_value(document.clone()).unwrap();
        let refused = validate_manifest(&read).unwrap_err().to_string();
        assert!(refused.contains("/previous_hash: "), "{refused}");
    }
}
