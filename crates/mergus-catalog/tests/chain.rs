//! The hash chain of the manifests of an environment (MG-REQ-0250).

mod common;

use std::path::Path;

use common::{manifest, manifest_id};
use mergus_catalog::{CatalogStore, ChainError, manifest_hash, seal, verify_chain};
use mergus_contracts::{canonical_json, hash::sha256_hex};
use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::Value;

/// Writes the chain `1 <- 2 <- 3` and returns the path of each manifest file.
fn chain(store: &CatalogStore<'_>) -> Vec<String> {
    let mut previous: Option<(mergus_catalog::ManifestId, String)> = None;
    let mut paths = Vec::new();
    for digit in ['1', '2', '3'] {
        let id = manifest_id(digit);
        let body = manifest(&id, previous.as_ref().map(|(id, _)| id));
        let sealed = seal(body, previous.as_ref().map(|(_, hash)| hash.as_str())).unwrap();
        store.write_manifest(&id, sealed.bytes()).unwrap();
        paths.push(format!("/gold/catalog/manifests/{}.json", id.as_str()));
        previous = Some((id, sealed.hash().to_owned()));
    }
    paths
}

#[test]
fn mg_req_0250_manifest_chain_verifies() {
    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let paths = chain(&store);

    let first: Value = serde_json::from_slice(&fs.read(Path::new(&paths[0])).unwrap()).unwrap();
    assert_eq!(
        first["previous_hash"],
        Value::Null,
        "the first has no predecessor"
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

    assert_eq!(verify_chain(&store, &manifest_id('3')).unwrap(), 3);

    let mut changed = second.clone();
    changed["environment"] = Value::String("dev".to_owned());
    fs.write(Path::new(&paths[1]), canonical_json(&changed).as_bytes())
        .unwrap();
    let result = verify_chain(&store, &manifest_id('3'));
    assert!(
        matches!(&result, Err(ChainError::Changed { manifest_id }) if *manifest_id == "2".repeat(32)),
        "{result:?}"
    );

    let fs = SimFileSystem::new();
    let store = CatalogStore::local(&fs, Path::new("/gold"));
    let paths = chain(&store);
    fs.remove_file(Path::new(&paths[0])).unwrap();
    let result = verify_chain(&store, &manifest_id('3'));
    assert!(
        matches!(&result, Err(ChainError::Missing { manifest_id }) if *manifest_id == "1".repeat(32)),
        "{result:?}"
    );
}
