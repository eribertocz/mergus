//! Tables go from raw to gold (MG-REQ-0392).

use serde_json::Value;

use super::{events, external, model, seen, shop};
use crate::support::mergus;

/// The warnings of `mergus <args> --json` in `root`, which ends with `exit`: code, place and
/// message, with the hint.
#[cfg(test)]
pub(super) fn warned(root: &std::path::Path, args: &[&str], exit: i32) -> Vec<[String; 4]> {
    let events = events(root, args, exit);
    let own = events
        .iter()
        .filter(|event| event["type"] == "diagnostic" && event["severity"] == "warning");
    let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
    own.map(|event| {
        let place = &event["location"];
        [
            text(&event["code"]),
            format!("{}:{}", text(&place["file"]), place["line"]),
            text(&event["message"]),
            text(&event["hint"]),
        ]
    })
    .collect()
}

/// Writes the model `name` of `schema`, whose one column `select` computes from `inputs`.
#[cfg(test)]
fn layer(root: &std::path::Path, (schema, name): (&str, &str), inputs: &str, select: &str) {
    let text = format!("name: {schema}.{name}\ninputs: {{{inputs}}}\ncolumns: {{id: int64}}\n");
    model(root, name, &text, select);
}

/// A project where gold reads gold, intermediate and raw.
#[cfg(test)]
fn layers() -> Option<std::path::PathBuf> {
    let tables = "[tables.orders]\nkey = \"id\"\n";
    let statements = [
        "CREATE TABLE orders (id BIGINT)",
        "INSERT INTO orders VALUES (1), (2)",
    ];
    let root = shop("pauta-layers", tables, &statements)?;
    external(&root, "orders", "id: int64");
    layer(
        &root,
        ("gold", "sales"),
        "o: raw.orders",
        "SELECT id FROM o",
    );
    layer(
        &root,
        ("intermediate", "clean"),
        "o: raw.orders",
        "SELECT id FROM o",
    );
    layer(
        &root,
        ("gold", "total"),
        "a: gold.sales, b: intermediate.clean, c: raw.orders",
        "SELECT id FROM a JOIN b USING (id) JOIN c USING (id)",
    );
    Some(root)
}

#[test]
fn mg_req_0392_intermediate_that_reads_gold_warns() {
    let Some(root) = layers() else {
        return;
    };
    // Gold reads gold, intermediate and raw with no warning.
    assert!(warned(&root, &["validate"], 0).is_empty());

    layer(
        &root,
        ("intermediate", "best"),
        "c: intermediate.clean,\n  s: gold.sales",
        "SELECT s.id FROM s JOIN c USING (id)",
    );
    let told = warned(&root, &["validate"], 0);
    let [[code, place, message, hint]] = &told[..] else {
        panic!("{told:?}");
    };
    assert_eq!(code, "MG-0321");
    assert_eq!(place, "code/models/best.model.yaml:4");
    for named in ["`intermediate.best`", "`gold.sales`"] {
        assert!(message.contains(named), "{message}");
    }
    // Both ways out.
    for way in ["`gold`", "`intermediate`"] {
        assert!(hint.contains(way), "{hint}");
    }
    // It stops neither the run nor the publication.
    layer(
        &root,
        ("gold", "top"),
        "b: intermediate.best",
        "SELECT id FROM b",
    );
    let told = warned(&root, &["run"], 0);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(seen(&root, "gold.top"), [["1"], ["2"]]);

    // A circle stays an error.
    layer(
        &root,
        ("gold", "sales"),
        "o: intermediate.best",
        "SELECT id FROM o",
    );
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(1));
    assert!(events.iter().any(|event| event["rule"] == "T102"));
}
