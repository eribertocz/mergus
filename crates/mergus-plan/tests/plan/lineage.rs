//! The names of the inputs of a column lineage (MG-REQ-0676.1, MG-REQ-1122.3).

use std::collections::BTreeSet;

use mergus_plan::{ColumnLineage, InputColumn, LineageEntry};

/// A lineage of one column and one `*`, both of `input`.
#[cfg(test)]
fn of(input: &str) -> ColumnLineage {
    let source = InputColumn {
        input: input.to_owned(),
        column: "id".to_owned(),
    };
    ColumnLineage::Resolved(vec![
        LineageEntry::Column {
            name: "id".to_owned(),
            sources: BTreeSet::from([source]),
        },
        LineageEntry::Star {
            input: input.to_owned(),
            except: BTreeSet::from(["id".to_owned()]),
        },
    ])
}

#[test]
fn mg_req_0676_an_input_named_without_its_schema_is_the_raw_table() {
    let inputs = ["orders", "raw.orders", "raw.codes"].map(str::to_owned);
    for (written, named) in [
        ("codes", "raw.codes"),
        ("raw.codes", "raw.codes"),
        // A model goes before the raw table of its name.
        ("orders", "orders"),
        ("unknown", "unknown"),
    ] {
        assert_eq!(of(written).qualified(&inputs), of(named), "{written}");
    }
    let opaque = ColumnLineage::Opaque { part: None };
    assert_eq!(opaque.clone().qualified(&inputs), opaque);
}
