//! What a table of a query is: one that a `WITH` names, or one of outside. The lock of the SQL of a
//! model, its lineage and the preview of its steps ask it here, so that no two of them differ from
//! each other, nor from DuckDB.

use serde_json::{Map, Value};

/// Whether `first` and `second` are one name for a `WITH`. DuckDB takes only the letters of ASCII
/// without case, so that `É` and `é` are two.
#[must_use]
pub fn is_one_with(first: &str, second: &str) -> bool {
    first.eq_ignore_ascii_case(second)
}

/// The names that the `WITH` of a query give, as they are seen at a place of its tree.
#[derive(Clone, Debug, Default)]
pub struct WithNames(Vec<String>);

impl WithNames {
    /// Whether a query at this place reads `table` from a `WITH`.
    #[must_use]
    pub fn give(&self, table: &str) -> bool {
        self.0.iter().any(|name| is_one_with(name, table))
    }

    /// Visits what `node` holds, with the names that each part of it sees: `visit` has them, the
    /// key of the part and the part. The query of a `WITH` sees the names before its own, and only
    /// the part of a recursive one that is repeated sees its own.
    pub fn each<'a>(
        &mut self,
        node: &'a Map<String, Value>,
        mut visit: impl FnMut(&mut Self, &'a str, &'a Value),
    ) {
        let outer = self.0.len();
        for (name, query) in with(node) {
            visit(self, "query", query);
            self.0.push(name.to_owned());
        }
        let own = node.get("cte_name").and_then(Value::as_str);
        let is_repeated = |key: &str| own.is_some() && key == "right";
        let others = node.iter().filter(|(key, _)| *key != "cte_map");
        for (key, child) in others.filter(|(key, _)| !is_repeated(key)) {
            visit(self, key, child);
        }
        if let (Some(own), Some(repeated)) = (own, node.get("right")) {
            self.0.push(own.to_owned());
            visit(self, "right", repeated);
        }
        self.0.truncate(outer);
    }
}

/// The name and what follows it of each `WITH` of `node`, in order.
fn with(node: &Map<String, Value>) -> impl Iterator<Item = (&str, &Value)> {
    let map = node.get("cte_map").and_then(|ctes| ctes.get("map"));
    let entries = map.and_then(Value::as_array).into_iter().flatten();
    entries.filter_map(|cte| Some((cte.get("key")?.as_str()?, cte.get("value")?)))
}
