//! The published tables that come from a table of raw whose rows are of an earlier load than the
//! others (MG-REQ-0755.3).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_manifest_v1::OlderInput;
use mergus_contracts::time::rfc3339;
use mergus_load::tables_read;
use mergus_project::ReadProject;

use crate::selection::raw_inputs;

/// The tables of `older` that each published model of `read` comes from, directly or through
/// others, sorted; no entry for a model that comes from none.
pub(super) fn of_published(
    read: &ReadProject,
    older: &[mergus_load::OlderInput],
) -> BTreeMap<String, Vec<OlderInput>> {
    let mut found: BTreeMap<String, Vec<OlderInput>> = BTreeMap::new();
    let older: BTreeSet<_> = older.iter().collect();
    for older in older {
        let input = OlderInput {
            table: older.table.clone(),
            loaded_at: rfc3339(older.loaded_at.unix_nanos()),
        };
        for model in after(read, &older.table) {
            found.entry(model).or_default().push(input.clone());
        }
    }
    found.retain(|name, _| {
        let mut models = read.models.iter().map(|model| &model.options);
        models.any(|options| options.name == *name && options.is_published())
    });
    found
}

/// The models of `read` that read `table` of raw, directly or through others.
fn after(read: &ReadProject, table: &str) -> BTreeSet<String> {
    let (configuration, seeds) = (&read.configuration, &read.seeds.seeds);
    let reads = |name: &String| {
        let names = raw_inputs(read, [name]);
        tables_read(configuration, seeds, &names).contains(table)
    };
    let models = read.models.iter();
    let mut pending: Vec<&String> = models
        .map(|model| &model.options.name)
        .filter(|name| reads(name))
        .collect();
    let mut found = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if found.insert(name.clone()) {
            let readers = read.models.iter();
            let readers = readers.filter(|model| model.inputs.contains(name));
            pending.extend(readers.map(|model| &model.options.name));
        }
    }
    found
}
