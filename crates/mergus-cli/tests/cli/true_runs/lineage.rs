//! MG-REQ-1122: the lineage of a published model through the models it reads, after a run that
//! computed them all and after one that skipped some of them.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_ports::sql;
use mergus_sim::WrittenModel;

use super::{code_of, gold_project};
use crate::new_rows_run::{actions, can_publish};
use crate::support::{declare, mergus, write};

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
    let feed = "gold.sales.feed.amount";
    let columns = names(["gold.sales.a.total", "intermediate.clean.amount", feed]);
    assert_eq!(nodes(root, "gold.sales.a.total", "--upstream"), columns);
    assert_eq!(nodes(root, feed, "--downstream"), columns);
    let tables = nodes(root, "gold.sales.a", "--upstream");
    for name in ["gold.sales.a", "intermediate.clean", "gold.sales.feed"] {
        let found = |node: &String| node.starts_with(name);
        assert!(tables.iter().any(found), "{name}: {tables:?}");
    }
}

/// The models of [`three_levels`].
#[cfg(test)]
fn levels() -> [WrittenModel; 3] {
    let amounts = ["id: int32", "amount: int32"];
    let totals = ["id: int32", "total: int64"];
    [
        WrittenModel::sql(
            "gold.sales.feed",
            &[],
            &amounts,
            "SELECT 1 AS id, 2 AS amount",
        ),
        WrittenModel::sql(
            "intermediate.clean",
            &["gold.sales.feed"],
            &amounts,
            "SELECT id, amount FROM feed",
        ),
        WrittenModel::sql(
            "gold.sales.a",
            &["intermediate.clean"],
            &totals,
            "SELECT id, sum(amount)::BIGINT AS total FROM clean GROUP BY id",
        ),
    ]
}

#[test]
fn mg_req_1122_6_the_lineage_of_a_run_that_skipped_steps_is_whole() {
    if !can_publish() {
        return;
    }
    let root = gold_project("three-levels", &levels());
    let run = ["run", "--json"];
    super::passes(&root, &run);
    three_levels(&root);
    super::passes(&root, &run);
    three_levels(&root);
    write(
        &code_of(&root, "a"),
        "SELECT id, max(amount)::BIGINT AS total FROM clean GROUP BY id",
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
    let root = gold_project("lineage-of-another", &levels());
    let b = "SELECT NULL::INT AS id";
    let b = WrittenModel::sql("gold.sales.b", &[], &super::NEEDED, b);
    declare(&root, &[b]);
    let b = code_of(&root, "b");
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
    let (feed, one, both) = (
        ["gold.sales.feed"],
        ["Id: int32"],
        ["Id: int32", "amount: int32"],
    );
    let models = [
        WrittenModel::sql(
            "gold.sales.feed",
            &[],
            &both,
            "SELECT 1 AS \"Id\", 2 AS amount",
        ),
        WrittenModel::sql(
            "gold.sales.a",
            &feed,
            &one,
            "SELECT * EXCLUDE (amount) FROM feed",
        ),
        WrittenModel::sql("gold.sales.b", &feed, &both, "SELECT * FROM feed"),
    ];
    let root = gold_project("star", &models);
    super::passes(&root, &["run", "--json"]);
    assert_eq!(
        nodes(&root, "gold.sales.a.Id", "--upstream"),
        names(["gold.sales.a.Id", "gold.sales.feed.Id"])
    );
    let feed = "gold.sales.feed.amount";
    let amounts = names(["gold.sales.b.amount", feed]);
    assert_eq!(nodes(&root, feed, "--downstream"), amounts);
}
