//! The functions and the names of the session that the SQL of a model may use (MG-REQ-0606.1).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use mergus_contracts::text;
use serde_json::{Map, Value};

use super::{Review, member};
use crate::pauta::{Rule, comparable};

/// The functions of DuckDB that give a value and read nothing outside of their arguments, one a
/// line (MG-REQ-0606.1).
const FUNCTIONS: &str = include_str!("../functions.txt");

/// The functions of DuckDB that give rows and read nothing outside of their arguments.
const ROW_FUNCTIONS: [&str; 8] = [
    "generate_series",
    "json_each",
    "json_tree",
    "range",
    "regexp_split_to_table",
    "repeat",
    "repeat_row",
    "unnest",
];

/// The names that DuckDB reads as a value of the session when no column has them.
const SESSION_VALUES: [&str; 6] = [
    "current_catalog",
    "current_role",
    "current_schema",
    "current_user",
    "session_user",
    "user",
];

static ALLOWED: LazyLock<BTreeSet<&str>> = LazyLock::new(|| FUNCTIONS.lines().collect());

impl Review<'_> {
    /// Checks a function that gives rows.
    pub(super) fn rows_of(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let function = node.get("function").and_then(Value::as_object);
        let name = function.map_or("", |function| member(function, "function_name"));
        let plain = function.is_some_and(is_of_duckdb);
        if !plain || !ROW_FUNCTIONS.contains(&name.to_lowercase().as_str()) {
            self.fault(Rule::T203, at, text!("project-pauta-function", name));
        }
    }

    /// Checks that a `PIVOT` does not take its values from a type.
    pub(super) fn pivot(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let pivots = node.get("pivots").and_then(Value::as_array);
        for pivot in pivots.into_iter().flatten().filter_map(Value::as_object) {
            if !member(pivot, "pivot_enum").is_empty() {
                self.fault(Rule::T214, at, text!("project-pauta-pivot"));
            }
        }
    }

    /// Walks the arguments of a function that gives rows.
    pub(super) fn arguments(&mut self, function: &Value, at: Option<usize>) {
        for child in function.as_object().into_iter().flat_map(Map::values) {
            self.value(child, at);
        }
    }

    /// Checks one expression: a function, a parameter, or a name of the session.
    pub(super) fn expression(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        match member(node, "class") {
            "FUNCTION" | "WINDOW" => {
                let name = member(node, "function_name");
                let known = ALLOWED.contains(name.to_lowercase().as_str());
                if !name.is_empty() && !(known && is_of_duckdb(node)) {
                    self.fault(Rule::T203, at, text!("project-pauta-function", name));
                }
            }
            "PARAMETER" => {
                let name = member(node, "identifier");
                self.fault(Rule::T202, at, text!("project-pauta-parameter", name));
            }
            "COLUMN_REF" => {
                let names = node.get("column_names").and_then(Value::as_array);
                if let Some([name]) = names.map(Vec::as_slice)
                    && let Some(name) = name.as_str()
                    && SESSION_VALUES.contains(&name.to_lowercase().as_str())
                    && !self.columns.contains(&comparable(name))
                    && !self.aliases.contains(&comparable(name))
                {
                    self.fault(Rule::T203, at, text!("project-pauta-session-value", name));
                }
            }
            _ => {}
        }
    }
}

/// Whether the function of `node` is named without a schema, or by the one of DuckDB.
fn is_of_duckdb(node: &Map<String, Value>) -> bool {
    let (catalog, schema) = (member(node, "catalog"), member(node, "schema"));
    catalog.is_empty() && schema.is_empty()
}
