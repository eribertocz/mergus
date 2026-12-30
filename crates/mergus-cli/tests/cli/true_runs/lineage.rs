//! MG-REQ-1122: the lineage of a published model through the models it reads, after a run that
//! computed them all and after one that skipped some of them.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_ports::sql;

use super::{gold_project, model};
use crate::new_rows_run::{actions, can_publish};
use crate::support::{mergus, write};

/// The names of the nodes `mergus lineage <arguments>` finds in `root`, with their columns.
#[cfg(test)]
fn nodes(root: &Path, table: &str, direction: &str) -> BTreeSet<String> {
    let (documents, code, stderr) = mergus(root, &["lineage", table, direction, "--json"]);
    assert_eq!(code, Some(0), "{documents:#?}\n{stderr}");
    let document = documents.first().unwrap();
    let nodes = document["nodes"].as_array().unwrap();
    nodes
        .iter()
        .map(|node| {
            let name = node["name"].as_str().unwrap();
            match node["column"].as_str() {
                Some(column) => format!("{name}.{column}"),
                None => name.to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
fn names<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
    names.map(str::to_owned).into()
}

/// Asserts the lineage of the three levels `feed`, `clean` and `a`.
#[cfg(test)]
fn three_levels(root: &Path) {
    let columns = names(["a.total", "clean.amount", "feed.amount"]);
    assert_eq!(nodes(root, "a.total", "--upstream"), columns);
    assert_eq!(nodes(root, "feed.amount", "--downstream"), columns);
    let tables = nodes(root, "a", "--upstream");
    for name in ["a", "clean", "feed"] {
        let found = |node: &String| node.split('.').next() == Some(name);
        assert!(tables.iter().any(found), "{name}: {tables:?}");
    }
}

#[test]
fn mg_req_1122_6_the_lineage_of_a_run_that_skipped_steps_is_whole() {
    if !can_publish() {
        return;
    }
    let models = [
        ("gold/sales/feed.sql", "SELECT 1 AS id, 2 AS amount"),
        ("clean.sql", "SELECT id, amount FROM feed"),
        (
            "gold/sales/a.sql",
            "SELECT id, sum(amount)::BIGINT AS total FROM clean GROUP BY id",
        ),
    ];
    let root = gold_project("three-levels", &models);
    let run = ["run", "--json"];
    super::passes(&root, &run);
    three_levels(&root);
    super::passes(&root, &run);
    three_levels(&root);
    write(
        &model(&root, "gold/sales/a.sql"),
        "SELECT id, max(amount) AS total FROM clean GROUP BY id",
    );
    let computed = actions(&super::passes(&root, &run));
    let skipped = computed.iter().filter(|(_, action)| action == "skip");
    assert_eq!(skipped.count(), 2, "{computed:?}");
    three_levels(&root);
}

#[test]
fn mg_req_1122_6_the_run_that_publishes_the_results_of_another_holds_their_lineage() {
    if !can_publish() {
        return;
    }
    let models = [
        ("gold/sales/feed.sql", "SELECT 1 AS id, 2 AS amount"),
        ("clean.sql", "SELECT id, amount FROM feed"),
        (
            "gold/sales/a.sql",
            "SELECT id, sum(amount)::BIGINT AS total FROM clean GROUP BY id",
        ),
        ("gold/sales/b.sql", "SELECT 1 AS id"),
        (
            "gold/sales/mergus.toml",
            "[b]\nchecks = { not_null = [\"id\"] }\n",
        ),
    ];
    let root = gold_project("lineage-of-another", &models);
    let b = model(&root, "gold/sales/b.sql");
    write(&b, "SELECT NULL::INT AS id");
    let (events, code, stderr) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(2), "{events:#?}\n{stderr}");
    write(&b, "SELECT 1 AS id");
    // What a run that failed computed is in the operations too.
    let computed = super::counted(
        &root,
        &sql!("SELECT count(DISTINCT model) FROM operations.main.lineage"),
    );
    assert_eq!(computed, 2);
    let steps = actions(&super::passes(&root, &["run", "--json"]));
    let skipped = steps.iter().filter(|(_, action)| action == "skip");
    assert_eq!(skipped.count(), 3, "{steps:?}");
    three_levels(&root);
}

/// The columns a `*` takes are those the table has, but for the excluded ones.
#[test]
fn mg_req_1122_3_a_star_takes_the_columns_of_its_table() {
    if !can_publish() {
        return;
    }
    let models = [
        ("gold/sales/feed.sql", "SELECT 1 AS \"Id\", 2 AS amount"),
        ("gold/sales/a.sql", "SELECT * EXCLUDE (amount) FROM feed"),
        ("gold/sales/b.sql", "SELECT * FROM feed"),
    ];
    let root = gold_project("star", &models);
    super::passes(&root, &["run", "--json"]);
    assert_eq!(
        nodes(&root, "a.Id", "--upstream"),
        names(["a.Id", "feed.Id"])
    );
    let amounts = names(["b.amount", "feed.amount"]);
    assert_eq!(nodes(&root, "feed.amount", "--downstream"), amounts);
}
