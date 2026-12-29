//! MG-REQ-1546.3: a reader accepts a document of the version of the contract it knows, and refuses
//! one of another version.

use mergus_contracts::{ReadError, read};
use serde_json::{Value, json};

use crate::generated::sample_v1;

use sample_v1::{Sample, SampleKind};

/// A document of the `sample` contract.
#[cfg(test)]
fn document() -> Value {
    json!({
        "contract": "sample",
        "contract_version": 1,
        "name": "orders",
        "kind": "view",
        "location": { "path": "sales/orders", "depth": 2 },
        "tags": ["daily"],
        "owner": { "team": "finance" }
    })
}

#[test]
fn mg_req_1546_the_known_version_is_read() {
    let sample: Sample = read(&document()).unwrap();
    assert_eq!(sample.kind, SampleKind::View);
    assert_eq!(sample.location.depth, Some(2));
}

#[test]
fn mg_req_1546_other_versions_and_unknown_fields_refused() {
    let mut document = document();
    document["contract_version"] = json!(2);
    let error = read::<Sample>(&document).unwrap_err();
    assert!(matches!(
        error,
        ReadError::Invalid {
            contract: "sample",
            ..
        }
    ));
    assert!(error.to_string().contains("/contract_version"));
    document["contract_version"] = json!(1);
    document["added_later"] = json!(true);
    assert!(matches!(
        read::<Sample>(&document),
        Err(ReadError::Invalid { .. })
    ));
}
