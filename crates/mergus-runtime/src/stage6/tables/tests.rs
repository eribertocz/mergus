//! The entries that stage 6 starts from.

use super::*;

/// An entry at `/before`, not encrypted, of data of `before`, without a target.
fn entry(name: &str) -> Table {
    let mut entry = new_entry(name, "/before");
    entry.freshness.data_as_of = Some("before".to_owned());
    entry
}

/// The gold model `name` of a plan, not written by the run.
fn planned(name: &str, copied: bool, reused: bool) -> PlanTable {
    PlanTable {
        model: name.to_owned(),
        name: name.to_owned(),
        physical: name.to_owned(),
        definition: String::new(),
        fingerprint: String::new(),
        rows: None,
        previous: Some(entry(name)),
        copied,
        reused,
        elsewhere: false,
    }
}

/// MG-REQ-0259: an entry not written keeps its `data_as_of` and takes the declared target;
/// one of `prod` keeps both. Only one copied from another gold keeps where it is.
#[test]
fn mg_req_0259_only_entries_of_prod_keep_their_target() {
    let tables = Tables {
        planned: vec![
            planned("skipped", false, false),
            planned("copied", true, false),
            planned("reused", false, true),
        ],
        kept: vec![entry("kept"), entry("removed")],
        levels: BTreeMap::new(),
        crossed: BTreeSet::new(),
        lineage: BTreeMap::new(),
    };
    let declared = Freshness {
        data_as_of: Some("now".to_owned()),
        fresh: Some("1d".to_owned()),
    };
    let names = ["skipped", "copied", "reused", "kept"];
    let declared: Members = names.map(|name| (name.to_owned(), declared.clone())).into();
    let gold = tables.gold("/gold", true, &declared);
    let found: Vec<_> = gold
        .iter()
        .map(|table| {
            let entry = &table.entry;
            assert!(table.write.is_none());
            assert_eq!(entry.freshness.data_as_of.as_deref(), Some("before"));
            let fresh = entry.freshness.fresh.as_deref();
            let place = (entry.location.as_str(), entry.encrypted);
            (entry.name.as_str(), place, fresh)
        })
        .collect();
    let expected = [
        ("skipped", ("/gold", true), Some("1d")),
        ("copied", ("/before", false), None),
        ("reused", ("/gold", true), None),
        ("kept", ("/gold", true), Some("1d")),
        ("removed", ("/gold", true), None),
    ];
    assert_eq!(found, expected);
}
