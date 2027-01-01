//! Definition hashes and physical table names (MG-REQ-1201).

use std::collections::BTreeMap;

use mergus_contracts::canonical_json;
use mergus_contracts::hash::sha256_hex;
use serde_json::{Map, Value};

use crate::Storage;
use crate::graph::Graph;
use crate::period::hashed;

/// The number of characters of the definition hash a physical table name ends with
/// (MG-REQ-1201.2).
pub const PHYSICAL_SUFFIX: usize = 8;

/// The physical table of the gold model published as `logical` whose definition hash is
/// `definition`: `<logical>__<h>`, `<h>` the first [`PHYSICAL_SUFFIX`] characters of the
/// hash (MG-REQ-1201.2).
#[must_use]
pub fn physical_name(logical: &str, definition: &str) -> String {
    let suffix = definition.get(..PHYSICAL_SUFFIX).unwrap_or(definition);
    format!("{logical}__{suffix}")
}

/// The table that keeps the result of the model `model`, which is not of gold, whose definition hash
/// is `definition`, in the schema `intermediate` of the store: the [`physical_name`] of `orders` for
/// `intermediate.orders`, and of the whole name for a model of another schema.
#[must_use]
pub fn stored_name(model: &str, definition: &str) -> String {
    let own = model.strip_prefix("intermediate.");
    let own = own.filter(|table| !table.contains('.'));
    physical_name(own.unwrap_or(model), definition)
}

/// The name of the table that `storage` keeps the result of `model` in, whose definition hash is
/// `definition`: that of [`physical_name`] in gold, that of [`stored_name`] for an intermediate.
pub(crate) fn table_name(storage: Storage, model: &str, definition: &str) -> String {
    match storage {
        Storage::Internal => stored_name(model, definition),
        Storage::Published => physical_name(model, definition),
    }
}

/// That table with its schema.
pub(crate) fn place(storage: Storage, model: &str, definition: &str) -> String {
    let table = table_name(storage, model, definition);
    match table.contains('.') {
        true => table,
        false => format!("intermediate.{table}"),
    }
}

/// The definition hash of every model of `graph`, upstream models first (MG-REQ-1201.1): the
/// lowercase hexadecimal SHA-256 of the canonical JSON of the object `code`, `config` and
/// `output_contract`, as in its fingerprint, and `upstream`, the local name of each upstream model
/// to its definition hash. Raw tables, data versions and engine versions never enter it.
pub(crate) fn definitions<'a>(graph: &Graph<'a>) -> BTreeMap<&'a str, String> {
    let mut found: BTreeMap<&str, String> = BTreeMap::new();
    for name in &graph.order {
        let Some(model) = graph.models.get(name) else {
            continue;
        };
        let upstream: Map<String, Value> = model
            .inputs
            .iter()
            .filter_map(|(local, input)| {
                let hash = found.get(input.as_str())?;
                Some((local.clone(), Value::from(hash.as_str())))
            })
            .collect();
        let config: Map<String, Value> = model
            .config
            .iter()
            .map(|(key, value)| (key.clone(), hashed(key, value)))
            .collect();
        let mut object = Map::new();
        object.insert("code".to_owned(), Value::from(model.code.as_str()));
        object.insert("config".to_owned(), Value::Object(config));
        object.insert("output_contract".to_owned(), Value::Null);
        object.insert("upstream".to_owned(), Value::Object(upstream));
        let hash = sha256_hex(canonical_json(&Value::Object(object)).as_bytes());
        found.insert(name, hash);
    }
    found
}
