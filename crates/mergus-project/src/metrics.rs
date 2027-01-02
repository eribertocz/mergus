//! The metrics of the semantic model of a project that read what changes in a table
//! (MG-REQ-0668.1). The model is Menura's: this reads the names in it, and judges nothing of it.

use crate::pauta::yaml::{Node, read};
use crate::sql::lex::tokens;
use crate::{Breaking, comparable};

/// The metrics of the semantic model `text` that read what `changes` of the table `name`, in
/// order; none for a text that is not a model, of which Menura says what is wrong.
#[must_use]
pub fn metrics_of(text: &str, name: &str, changes: &[Breaking]) -> Vec<String> {
    let Ok(document) = read(text.as_bytes()) else {
        return Vec::new();
    };
    let models = document.get("semantic_model").map_or(&[][..], Node::items);
    let mut found: Vec<String> = models
        .iter()
        .flat_map(|model| of_model(model, name, changes))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// The metrics of the one semantic model `model` that read what `changes` of the table `name`.
fn of_model(model: &Node, name: &str, changes: &[Breaking]) -> Vec<String> {
    let list = |node: &Node, key: &str| node.get(key).map_or(Vec::new(), |it| it.items().to_vec());
    let named = |node: &Node| node.get("name").and_then(Node::text).map(comparable);
    let mut read = Vec::new();
    for dataset in list(model, "datasets") {
        let source = dataset.get("source").and_then(Node::text);
        if source.map(comparable) != Some(comparable(name)) {
            continue;
        }
        let Some(of) = named(&dataset) else {
            continue;
        };
        for change in changes {
            let Some(column) = &change.column else {
                read.push((of.clone(), None));
                continue;
            };
            // A field gives the column under a name of its own.
            let fields = list(&dataset, "fields");
            let fields = fields.iter().filter(|field| {
                let words = expressions(field);
                words.iter().any(|(_, word)| *word == comparable(column))
            });
            read.extend(fields.filter_map(|field| Some((of.clone(), Some(named(field)?)))));
        }
    }
    let reads = |metric: &Node| {
        let words = expressions(metric);
        words.iter().any(|(before, word)| {
            read.iter().any(|(dataset, field)| match field {
                Some(field) => before.as_ref() == Some(dataset) && word == field,
                None => before.as_ref() == Some(dataset) || word == dataset,
            })
        })
    };
    let metrics = list(model, "metrics");
    let metrics = metrics.iter().filter(|metric| reads(metric));
    let names = metrics.filter_map(|metric| metric.get("name").and_then(Node::text));
    names.map(str::to_owned).collect()
}

/// Each name in the expressions of `node`, a field or a metric, with the one before its point.
fn expressions(node: &Node) -> Vec<(Option<String>, String)> {
    let dialects = node.get("expression").and_then(|it| it.get("dialects"));
    let dialects = dialects.map_or(&[][..], Node::items).iter();
    let texts = dialects.filter_map(|dialect| dialect.get("expression").and_then(Node::text));
    let mut found = Vec::new();
    for text in texts {
        let all = tokens(text).unwrap_or_default();
        let all: Vec<_> = all.iter().filter(|token| token.is_significant()).collect();
        for (at, token) in all.iter().enumerate() {
            let Some(name) = token.name(text) else {
                continue;
            };
            let before = at.checked_sub(2).and_then(|first| all.get(first..at));
            let before = match before {
                Some([dataset, point]) if point.is_symbol('.') => dataset.name(text),
                _ => None,
            };
            found.push((before.map(|it| comparable(&it)), comparable(&name)));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Text;

    use super::metrics_of;
    use crate::Breaking;

    const MODEL: &str = "semantic_model:\n\
        \x20 - name: shop\n\
        \x20   datasets:\n\
        \x20     - name: orders\n\
        \x20       source: gold.orders\n\
        \x20       fields:\n\
        \x20         - name: paid\n\
        \x20           expression: {dialects: [{dialect: ANSI_SQL, expression: amount}]}\n\
        \x20         - name: id\n\
        \x20           expression: {dialects: [{dialect: ANSI_SQL, expression: id}]}\n\
        \x20     - name: shops\n\
        \x20       source: gold.shops\n\
        \x20       fields:\n\
        \x20         - name: paid\n\
        \x20           expression: {dialects: [{dialect: ANSI_SQL, expression: amount}]}\n\
        \x20   metrics:\n\
        \x20     - name: total\n\
        \x20       expression: {dialects: [{dialect: ANSI_SQL, expression: SUM(orders.\"Paid\")}]}\n\
        \x20     - name: count\n\
        \x20       expression: {dialects: [{dialect: ANSI_SQL, expression: COUNT(orders.id)}]}\n\
        \x20     - name: shops\n\
        \x20       expression: {dialects: [{dialect: ANSI_SQL, expression: SUM(shops.paid)}]}\n\
        \x20     - name: apart\n\
        \x20       expression: {dialects: [{dialect: ANSI_SQL, expression: orders * id}]}\n";

    #[test]
    fn mg_req_0668_1_a_metric_is_named_when_it_reads_what_changes() {
        let change = |column: Option<&str>| Breaking {
            column: column.map(str::to_owned),
            change: Text::verbatim("c"),
        };
        let of = |table, column| metrics_of(MODEL, table, &[change(column)]);
        assert_eq!(of("gold.orders", Some("Amount")), ["total"]);
        assert_eq!(of("gold.orders", Some("id")), ["count"]);
        assert_eq!(of("gold.orders", None), ["apart", "count", "total"]);
        assert_eq!(of("gold.shops", Some("amount")), ["shops"]);
        assert!(of("gold.orders", Some("other")).is_empty());
        assert!(of("gold.none", None).is_empty());
        assert!(metrics_of("a: [", "gold.orders", &[change(None)]).is_empty());
    }
}
