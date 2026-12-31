//! Fingerprints (MG-REQ-0711, MG-REQ-0743), and the available results they name
//! (MG-REQ-0744.2).

use std::collections::BTreeMap;

use mergus_contracts::canonical_json;
use mergus_contracts::hash::sha256_hex;
use serde_json::{Map, Value};

use crate::period::hashed;
use crate::{PlanRequest, Storage, stored_name};

/// Everything a model's fingerprint is made of, and nothing else (MG-REQ-0743).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FingerprintInputs<'a> {
    /// The model file's text, CRLF turned into LF.
    pub code: &'a str,
    /// The effective option values, without origins.
    pub config: &'a BTreeMap<String, Value>,
    /// Each local name of an input to the upstream fingerprint, the version the caller gives, or
    /// `None`. The name of the table is not there: a renamed one changes nothing (MG-REQ-0390.3).
    pub inputs: &'a BTreeMap<String, Option<String>>,
    /// Each engine name to its version, as the caller gives.
    pub engines: &'a BTreeMap<String, String>,
}

/// Returns the fingerprint of `of`: the lowercase hexadecimal SHA-256 of the canonical JSON
/// of the object `code`, `config`, `inputs`, `parameters`, `engines`, `output_contract`. A model
/// has neither parameters nor an output contract, so the first is empty and the last `null`.
#[must_use]
pub fn fingerprint(of: &FingerprintInputs<'_>) -> String {
    let optional = |text: Option<&str>| text.map_or(Value::Null, Value::from);
    let mut object = Map::new();
    object.insert("code".to_owned(), Value::from(of.code));
    object.insert("config".to_owned(), map(of.config, hashed));
    object.insert(
        "inputs".to_owned(),
        map(of.inputs, |_, version| optional(version.as_deref())),
    );
    object.insert("parameters".to_owned(), Value::Object(Map::new()));
    object.insert(
        "engines".to_owned(),
        map(of.engines, |_, version| Value::from(version.as_str())),
    );
    object.insert("output_contract".to_owned(), Value::Null);
    sha256_hex(canonical_json(&Value::Object(object)).as_bytes())
}

/// The results the request gives, against the fingerprint, the definition hash and the storage
/// of each model, by name.
pub(crate) struct Results<'h, 'a> {
    pub(crate) request: &'h PlanRequest,
    pub(crate) fingerprints: &'h BTreeMap<&'a str, String>,
    pub(crate) definitions: &'h BTreeMap<&'a str, String>,
    pub(crate) storage: &'h BTreeMap<&'a str, Storage>,
}

impl Results<'_, '_> {
    /// Whether the result of `model` is available: the request reuses it, or holds one of its
    /// fingerprint. That of a stored intermediate is the one its row names (MG-REQ-0526.3); one
    /// in work counts only when the environment cannot store its own (MG-REQ-0526.4).
    pub(crate) fn is_available(&self, model: &str) -> bool {
        if is_reused(self.request, self.definitions, model) {
            return true;
        }
        let Some(print) = self.fingerprints.get(model) else {
            return false;
        };
        let in_work = self.request.available.contains(print);
        if self.storage.get(model) != Some(&Storage::Internal) || (in_work && !self.request.stores)
        {
            return in_work;
        }
        self.definitions
            .get(model)
            .and_then(|definition| self.request.stored.get(&stored_name(model, definition)))
            .is_some_and(|row| row.fingerprint == *print || (row.kept && in_work))
    }
}

/// Whether the request reuses the result of `model`: the definition it gives for `model`
/// equals the model's own (MG-REQ-1203.2).
pub(crate) fn is_reused(
    request: &PlanRequest,
    definitions: &BTreeMap<&str, String>,
    model: &str,
) -> bool {
    let own = definitions.get(model);
    own.is_some() && request.reuse.get(model) == own
}

/// A JSON object with the entries of `entries`, each value converted by `convert`,
/// which gets its key too.
fn map<T>(entries: &BTreeMap<String, T>, convert: impl Fn(&str, &T) -> Value) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| (key.clone(), convert(key, value)))
            .collect(),
    )
}
