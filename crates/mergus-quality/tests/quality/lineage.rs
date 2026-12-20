//! MG-REQ-0819.1: a warning propagates downstream through lineage of any layer, never
//! upstream.

use std::collections::{BTreeMap, BTreeSet};

use mergus_quality::propagate;

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn mg_req_0819_propagate_through_any_layer() {
    let upstream: BTreeMap<String, Vec<String>> = [
        ("silver", vec!["a"]),
        ("b", vec!["silver"]),
        ("c", vec!["b", "d"]),
        ("e", vec!["d"]),
    ]
    .into_iter()
    .map(|(model, parents)| {
        (
            model.to_owned(),
            parents.into_iter().map(str::to_owned).collect(),
        )
    })
    .collect();
    assert_eq!(
        propagate(&upstream, &names(&["a"])),
        names(&["a", "b", "c", "silver"])
    );
    assert_eq!(propagate(&upstream, &names(&["c"])), names(&["c"]));
    assert_eq!(propagate(&upstream, &names(&[])), names(&[]));
}
