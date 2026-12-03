//! The propagation of a warning through lineage to downstream tables (MG-REQ-0819.1).

use std::collections::{BTreeMap, BTreeSet};

/// The models that are warned: every model of `warned`, and every model that reads one of
/// them through `upstream`, transitively, through models of any layer (MG-REQ-0819.1).
/// `upstream` gives the direct upstream models of each model. A warning never propagates
/// upstream.
#[must_use]
pub fn propagate(
    upstream: &BTreeMap<String, Vec<String>>,
    warned: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut reached = warned.clone();
    loop {
        let found: Vec<&String> = upstream
            .iter()
            .filter(|(model, parents)| {
                !reached.contains(*model) && parents.iter().any(|parent| reached.contains(parent))
            })
            .map(|(model, _)| model)
            .collect();
        if found.is_empty() {
            return reached;
        }
        reached.extend(found.into_iter().cloned());
    }
}
