//! MG-REQ-0245, MG-REQ-0216, MG-REQ-0712: whatever happened to a project before, a run ends
//! without an internal error and publishes what the same project computed from nothing does.

use std::collections::BTreeMap;
use std::path::Path;

use mergus_catalog::{CatalogStore, DocumentKind};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, quote_integer, sql};
use mergus_sim::WrittenModel;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{Value, json};

use super::{code_of, delete, gold_project, manifest, passes, schema_of};
use crate::new_rows_run::can_publish;
use crate::support::{declare, mergus, published_in};

/// The sequences tried: each runs the binary about ten times.
const CASES: u32 = 6;

/// The models that are deleted and added again; `a` is in the Ossie model and stays.
const SOME: [&str; 2] = ["b", "c"];

/// What happens to a project.
#[derive(Clone, Debug)]
enum Step {
    /// The model gets the text of this number.
    Edit(&'static str, u8),
    /// Every model is run.
    Run,
    /// The model is run, when it is there.
    RunOne(&'static str),
    /// The model is deleted, when it is there.
    Delete(&'static str),
    /// The model is added, when it is not there.
    Add(&'static str),
    /// `prod` goes back to the manifest before.
    Rollback,
}

#[cfg(test)]
fn steps() -> impl Strategy<Value = Vec<Step>> {
    let all = || select(vec!["clean", "a", "b", "c"]);
    let some = || select(SOME.to_vec());
    let step = prop_oneof![
        3 => (all(), 0..3_u8).prop_map(|(name, text)| Step::Edit(name, text)),
        3 => Just(Step::Run),
        2 => all().prop_map(Step::RunOne),
        1 => some().prop_map(Step::Delete),
        1 => some().prop_map(Step::Add),
        1 => Just(Step::Rollback),
    ];
    vec(step, 4..9)
}

/// The text of each model there is, by name.
type Texts = BTreeMap<&'static str, u8>;

/// Makes the models of `root` those of `texts`: `clean` is not published, `a` and `b` read it,
/// and `c` reads nothing.
#[cfg(test)]
fn store(root: &Path, texts: &Texts) {
    for name in ["clean", "a", "b", "c"] {
        let Some(text) = texts.get(name) else {
            if RealFileSystem.exists(&code_of(root, name)).unwrap() {
                delete(root, name);
            }
            continue;
        };
        let text = quote_integer((*text).into());
        let clean = "intermediate.clean";
        let gold = format!("gold.sales.{name}");
        let id = "id: {type: int32, required: true}";
        let model = match name {
            "clean" => {
                let sql = sql!("SELECT {text} AS id, NULL::INT AS x", text);
                WrittenModel::sql(clean, &[], &["id: int32", "x: int32"], sql.as_str())
            }
            "c" => WrittenModel::sql(
                &gold,
                &[],
                &[id],
                sql!("SELECT {text} AS id", text).as_str(),
            ),
            _ => {
                let sql = sql!("SELECT id, x + {text} AS x FROM clean", text);
                WrittenModel::sql(&gold, &[clean], &[id, "x: int32"], sql.as_str())
            }
        };
        declare(root, &[model]);
    }
}

/// `value` without what names a run, a time or a version.
#[cfg(test)]
fn unversioned(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .iter()
            .filter(|(name, _)| !VERSIONED.contains(&name.as_str()))
            .map(|(name, value)| (name.clone(), unversioned(value)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(items) => items.iter().map(unversioned).collect(),
        _ => value.clone(),
    }
}

/// The fields of the documents and of a manifest's entry that name a version or a place.
const VERSIONED: [&str; 8] = [
    "document_id",
    "schema_document_id",
    "data_token",
    "data_version",
    "location",
    "pin",
    "data_as_of",
    "snapshot",
];

/// What `prod` of `root` publishes, without its versions: both documents and the entries.
#[cfg(test)]
fn published(root: &Path) -> Value {
    let current = manifest(root);
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let state = catalog
        .read_document(DocumentKind::State, &current.state_document_id)
        .unwrap();
    let state: Value = serde_json::from_slice(&state).unwrap();
    let mut tables = serde_json::to_value(&current.tables).unwrap();
    let entries = tables.as_array_mut().unwrap();
    entries.sort_by_key(|entry| entry["name"].to_string());
    unversioned(&json!({
        "schema": schema_of(root, &current),
        "state": state,
        "tables": tables,
    }))
}

/// Does `step` to `root`, whose models are `texts`.
#[cfg(test)]
fn take(root: &Path, texts: &mut Texts, step: &Step) {
    match *step {
        Step::Edit(name, text) => {
            if let Some(held) = texts.get_mut(name) {
                *held = text;
            }
        }
        Step::Delete(name) => {
            texts.remove(name);
        }
        Step::Add(name) => {
            texts.entry(name).or_insert(0);
        }
        Step::Run => {
            passes(root, &["run", "--json"]);
        }
        Step::RunOne(name) if texts.contains_key(name) => {
            let schema = if name == "clean" {
                "intermediate"
            } else {
                "gold.sales"
            };
            passes(root, &["run", "--json", &format!("{schema}.{name}")]);
        }
        Step::RunOne(_) => {}
        Step::Rollback => {
            // Without a manifest before the current one it is refused.
            let (events, code, stderr) = mergus(root, &["rollback", "prod", "--yes", "--json"]);
            let expected = [Some(0), Some(1), Some(2)];
            assert!(expected.contains(&code), "{code:?}\n{events:#?}\n{stderr}");
        }
    }
    store(root, texts);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: CASES,
        max_shrink_iters: 12,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn mg_req_0245_every_sequence_publishes_what_a_first_run_does(steps in steps()) {
        if can_publish() {
            let mut texts = Texts::from([("clean", 0), ("a", 0), ("b", 0)]);
            let root = gold_project("sequence", &[]);
            store(&root, &texts);
            // The Ossie model needs `a`: a first run of `b` alone is refused.
            passes(&root, &["run", "--json"]);
            for step in &steps {
                take(&root, &mut texts, step);
            }
            passes(&root, &["run", "--json"]);
            let first = gold_project("sequence-first", &[]);
            store(&first, &texts);
            passes(&first, &["run", "--json"]);
            prop_assert_eq!(published(&root), published(&first));
        }
    }
}
