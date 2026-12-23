//! Definition hashes and physical table names (MG-REQ-1201).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::canonical_json;
use mergus_contracts::hash::sha256_hex;
use serde_json::{Map, Value};

use crate::PlanRequest;
use crate::build::MACRO_INPUT;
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

/// The definition hash of every model of `graph`, upstream models first (MG-REQ-1201.1): the
/// lowercase hexadecimal SHA-256 of the canonical JSON of the object `code`, `config` and
/// `output_contract`, as in its fingerprint, and `upstream`, each upstream model's name to its
/// definition hash. A model that has any also gives `parameters`, its project parameters as in
/// its fingerprint, and `macros`, the name of each macro it uses to its hash, both from
/// `request`: another environment then computes it with its own. Raw tables, data versions, run
/// parameters and engine versions never enter it.
pub(crate) fn definitions<'a>(
    graph: &Graph<'a>,
    request: &PlanRequest,
) -> BTreeMap<&'a str, String> {
    let mut found: BTreeMap<&str, String> = BTreeMap::new();
    for name in &graph.order {
        let Some(model) = graph.models.get(name) else {
            continue;
        };
        let upstream: Map<String, Value> = model
            .inputs
            .iter()
            .filter_map(|input| {
                let hash = found.get(input.as_str())?;
                Some((input.clone(), Value::from(hash.as_str())))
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
        if let Some(parameters) = request.parameters.get(&model.name) {
            let parameters = parameters.clone().into_iter().collect();
            object.insert("parameters".to_owned(), Value::Object(parameters));
        }
        let macros = macros(&model.inputs, request);
        if !macros.is_empty() {
            object.insert("macros".to_owned(), Value::Object(macros));
        }
        let hash = sha256_hex(canonical_json(&Value::Object(object)).as_bytes());
        found.insert(name, hash);
    }
    found
}

/// The name of each macro among `inputs` to the hash `request` gives it.
fn macros(inputs: &BTreeSet<String>, request: &PlanRequest) -> Map<String, Value> {
    let hash = |input: &String| {
        let name = input.strip_prefix(MACRO_INPUT)?;
        let hash = request.versions.get(input)?.as_deref()?;
        Some((name.to_owned(), Value::from(hash)))
    };
    inputs.iter().filter_map(hash).collect()
}
