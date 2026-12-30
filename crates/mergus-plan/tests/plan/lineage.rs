//! The column lineage of a query, from the tree of DuckDB's real parser (MG-REQ-1035,
//! MG-REQ-1036.2), and the names of its inputs (MG-REQ-0388.1, MG-REQ-1122.3).

#![cfg(test)]

mod members;
mod parts;
mod queries;

use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::{ColumnLineage, InputColumn, LineageEntry, column_lineage};
use mergus_ports::SqlParser as _;
use mergus_ports::real::RealSqlParser;
use parts::PARTS;
use queries::{FOLLOWED, OPAQUE};
use serde_json::Value;

/// The queries that pass the columns of `{query}` on.
const THROUGH: [&str; 3] = [
    "{query}",
    "WITH _q AS ({query}) SELECT * FROM _q",
    "SELECT s.* FROM ({query}) AS s",
];

/// The tree of `query`.
fn tree(parser: &RealSqlParser, query: &str) -> Value {
    serde_json::from_str(&parser.parse(query).unwrap()).unwrap()
}

/// The output columns of `entries` that take a labelled column of `raw.runs`.
fn labelled(entries: &[LineageEntry]) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    for entry in entries {
        match entry {
            LineageEntry::Column { name, sources } => {
                let labelled = |it: &InputColumn| {
                    it.input == "raw.runs" && ["run_id", "detail"].contains(&&*it.column)
                };
                if sources.iter().any(labelled) {
                    found.insert(name.as_str());
                }
            }
            LineageEntry::Star { input, except } if input == "raw.runs" => {
                found.extend(
                    ["run_id", "detail"]
                        .iter()
                        .filter(|it| !except.contains(**it)),
                );
            }
            LineageEntry::Star { .. } => {}
        }
    }
    found
}

#[test]
fn mg_req_1035_2_a_column_takes_the_columns_its_expression_reads() {
    let parser = RealSqlParser::new();
    let mut wrong = Vec::new();
    for (query, expected) in FOLLOWED {
        let expected: BTreeSet<&str> = expected.iter().copied().collect();
        for form in THROUGH {
            let query = form.replace("{query}", query);
            match column_lineage(&tree(&parser, &query)) {
                ColumnLineage::Resolved(entries) if labelled(&entries) == expected => {}
                other => wrong.push(format!("{query}\n  {other:?}, expected {expected:?}")),
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `É` and `é` are two names for DuckDB, so that the second is a table.
#[test]
fn mg_req_1035_2_a_with_has_its_name_as_duckdb_reads_it() {
    let parser = RealSqlParser::new();
    let of = |name: &str| {
        let query = "WITH \"É\" AS (SELECT 1 AS id), A AS (SELECT 2 AS id) SELECT id FROM <name>"
            .replace("<name>", name);
        match column_lineage(&tree(&parser, &query)) {
            ColumnLineage::Resolved(entries) => entries,
            ColumnLineage::Opaque { .. } => panic!("{query} is not followed"),
        }
    };
    let column = |sources: &[(&str, &str)]| {
        let sources = sources.iter().map(|(input, column)| InputColumn {
            input: (*input).to_owned(),
            column: (*column).to_owned(),
        });
        let sources = sources.collect();
        vec![LineageEntry::Column {
            name: "id".to_owned(),
            sources,
        }]
    };
    assert_eq!(of("\"é\""), column(&[("é", "id")]));
    for own in ["\"É\"", "a"] {
        assert_eq!(of(own), column(&[]), "{own}");
    }
}

#[test]
fn mg_req_1035_3_a_query_that_is_not_followed_is_opaque() {
    let parser = RealSqlParser::new();
    let mut wrong = Vec::new();
    for query in OPAQUE {
        for form in THROUGH {
            let query = form.replace("{query}", query);
            if let ColumnLineage::Resolved(entries) = column_lineage(&tree(&parser, &query)) {
                wrong.push(format!("{query}\n  {entries:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn mg_req_1036_2_the_part_that_is_not_followed() {
    let parser = RealSqlParser::new();
    for (query, part) in PARTS {
        let lineage = column_lineage(&tree(&parser, query));
        let ColumnLineage::Opaque { part: found } = lineage else {
            panic!("{query}: {lineage:?}");
        };
        let found = found.map(|found| found.to_string());
        assert_eq!(found.as_deref(), *part, "{query}");
    }
}

/// A lineage of one column and one `*`, both of `input`.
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
fn mg_req_0388_1_the_lineage_has_the_table_of_each_local_name() {
    let inputs = [("orders", "raw.orders"), ("Año", "intermediate.years")];
    let inputs = inputs.map(|(local, table)| (local.to_owned(), table.to_owned()));
    let inputs = BTreeMap::from(inputs);
    for (written, named) in [
        ("orders", "raw.orders"),
        // The parser gives the name in the case of the code, and accents count.
        ("ORDERS", "raw.orders"),
        ("año", "intermediate.years"),
        ("ano", "ano"),
        ("unknown", "unknown"),
    ] {
        assert_eq!(of(written).qualified(&inputs), of(named), "{written}");
    }
    let opaque = ColumnLineage::Opaque { part: None };
    assert_eq!(opaque.clone().qualified(&inputs), opaque);
}
