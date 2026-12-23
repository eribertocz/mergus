//! Trees of SQL texts recorded from DuckDB's parser, so that no test of this crate links DuckDB.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::Value;

/// The tree of each SQL text, as the real `SqlParser` returned it (MG-REQ-0193), on one line
/// for each text.
static TREES: LazyLock<BTreeMap<String, Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../sql/trees.json")).unwrap());

/// The recorded tree of `sql`.
pub fn tree(sql: &str) -> &'static Value {
    TREES
        .get(sql)
        .unwrap_or_else(|| panic!("no tree is recorded for `{sql}`"))
}
