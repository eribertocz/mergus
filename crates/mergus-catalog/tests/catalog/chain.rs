//! The hash chain of the manifests of an environment (MG-REQ-0250).

#[cfg(test)]
use crate::common;

use std::path::Path;

use common::{chain, manifest, manifest_id};
use mergus_catalog::{CatalogStore, ChainError, manifest_hash, seal};
use mergus_contracts::{canonical_json, hash::sha256_hex};
use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::Value;

#[test]
fn mg_req_0250_a_manifest_holds_its_hash_and_that_of_the_one_before() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let paths = chain(&store);

    let first: Value = serde_json::from_slice(&fs.read(Path::new(&paths[0])).unwrap()).unwrap();
    assert!(first.get("previous_hash").is_none(), "no previous hash");
    assert!(
        first.get("previous_manifest_id").is_none(),
        "no predecessor"
    );
    let second_bytes = fs.read(Path::new(&paths[1])).unwrap();
    let second: Value = serde_json::from_slice(&second_bytes).unwrap();
    assert_eq!(second["previous_hash"], first["hash"]);
    assert_eq!(
        String::from_utf8(second_bytes).unwrap(),
        canonical_json(&second)
    );
    let mut without = second.clone();
    without.as_object_mut().unwrap().remove("hash");
    let expected = format!("sha256:{}", sha256_hex(canonical_json(&without).as_bytes()));
    assert_eq!(second["hash"], Value::String(expected.clone()));
    assert_eq!(manifest_hash(&second).unwrap(), expected);
}

#[test]
fn mg_req_0250_seal_refuses_a_half_link() {
    let first = manifest_id('1');
    let with_predecessor = manifest(&manifest_id('2'), Some(&first));
    let result = seal(with_predecessor, None);
    assert!(
        matches!(result, Err(ChainError::BrokenLink { .. })),
        "a predecessor needs its hash: {result:?}"
    );
    let hash = format!("sha256:{}", "a".repeat(64));
    let result = seal(manifest(&manifest_id('2'), None), Some(&hash));
    assert!(
        matches!(result, Err(ChainError::BrokenLink { .. })),
        "a hash needs its predecessor: {result:?}"
    );
}
