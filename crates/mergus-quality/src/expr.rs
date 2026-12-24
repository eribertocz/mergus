//! The SQL of an `expr`, checked on the `SqlParser` tree of `SELECT <text>` (MG-REQ-0193):
//! it parses as one condition (MG-REQ-0801.4), calls no non-deterministic function
//! (MG-REQ-0804.1), reads only the row it tests (MG-REQ-0807) and uses no parameter but
//! `$run_date` and `$run_time` (MG-REQ-0804.2).

use mergus_ports::{SqlText, sql};
use serde_json::{Map, Value};

use crate::{ExprParameter, RunParameter, row};

/// The functions an `expr` may not call, without case (MG-REQ-0804.1).
const CLOCK: [&str; 13] = [
    "current_date",
    "current_time",
    "current_timestamp",
    "localtime",
    "localtimestamp",
    "now",
    "today",
    "get_current_time",
    "get_current_timestamp",
    "transaction_timestamp",
    "random",
    "uuid",
    "gen_random_uuid",
];

/// The clock functions DuckDB binds without parentheses, which its tree writes as a
/// one-part column.
const BARE: [&str; 5] = [
    "current_date",
    "current_time",
    "current_timestamp",
    "localtime",
    "localtimestamp",
];

/// The length of `SELECT `, before the text in the locations of the tree.
const PREFIX: usize = "SELECT ".len();

/// The violation of the condition `text` as the query writes it: false or null. The
/// newline ends a line comment the text may end with.
pub(crate) fn negated(text: &SqlText) -> SqlText {
    sql!("NOT coalesce(({text}\n), false)", text)
}

/// Whether the tree `tree` of [`negated`] has no parse error: a clause the tree of
/// `SELECT <text>` drops, such as an unused `WINDOW`, cannot be spliced into the query.
pub(crate) fn splices(tree: &str) -> bool {
    serde_json::from_str::<Value>(tree)
        .ok()
        .and_then(|tree| tree.get("error").and_then(Value::as_bool))
        == Some(false)
}

/// Why the SQL of an `expr` is refused.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// It is malformed: the reason.
    Malformed(String),
    /// It calls this non-deterministic function, as written.
    Clock(String),
    /// It reads outside the row it tests through this construct (MG-REQ-0807).
    OutsideRow(String),
}

/// Checks `sql`, whose `SELECT <sql>` tree is the JSON text `tree`, and returns the run
/// parameters it uses, in the order of the text.
pub(crate) fn check(sql: &str, tree: &str) -> Result<Vec<ExprParameter>, Refusal> {
    let malformed = |reason: &str| Refusal::Malformed(reason.to_owned());
    let tree: Value =
        serde_json::from_str(tree).map_err(|_| malformed("the condition does not parse as SQL"))?;
    let condition = condition(&tree)
        .ok_or_else(|| malformed("the condition does not parse as one SQL expression"))?;
    let mut walk = Walk {
        sql,
        clock: None,
        outside: None,
        problem: None,
        parameters: Vec::new(),
    };
    walk.visit(condition);
    if let Some(function) = walk.clock {
        return Err(Refusal::Clock(function));
    }
    if let Some(construct) = walk.outside {
        return Err(Refusal::OutsideRow(construct));
    }
    if let Some(problem) = walk.problem {
        return Err(Refusal::Malformed(problem));
    }
    walk.parameters.sort_by_key(|parameter| parameter.start);
    Ok(walk.parameters)
}

/// The one expression of a tree that is exactly `SELECT <expression>`, with no clause.
fn condition(tree: &Value) -> Option<&Value> {
    if tree.get("error").and_then(Value::as_bool) != Some(false) {
        return None;
    }
    let [statement] = tree.get("statements")?.as_array()?.as_slice() else {
        return None;
    };
    let node = statement.get("node")?;
    let empty = |key: &str| {
        node.get(key).is_none_or(|value| match value {
            Value::Null => true,
            Value::Array(items) => items.is_empty(),
            _ => false,
        })
    };
    let bare = text(node, "type") == "SELECT_NODE"
        && node
            .get("from_table")
            .is_some_and(|from| text(from, "type") == "EMPTY")
        && [
            "where_clause",
            "group_expressions",
            "group_sets",
            "having",
            "qualify",
            "sample",
            "modifiers",
            "windows",
        ]
        .iter()
        .all(|key| empty(key))
        && node
            .get("cte_map")
            .and_then(|map| map.get("map"))
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty);
    let [condition] = node.get("select_list")?.as_array()?.as_slice() else {
        return None;
    };
    // An alias or a lone `*` parses, but cannot be a condition.
    let plain = text(condition, "alias").is_empty() && text(condition, "class") != "STAR";
    (bare && plain).then_some(condition)
}

fn text<'a>(node: &'a Value, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The walk of the condition's tree.
struct Walk<'a> {
    sql: &'a str,
    clock: Option<String>,
    outside: Option<String>,
    problem: Option<String>,
    parameters: Vec<ExprParameter>,
}

impl Walk<'_> {
    fn visit(&mut self, value: &Value) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| self.visit(item)),
            Value::Object(node) => {
                self.node(node);
                node.values().for_each(|child| self.visit(child));
            }
            _ => {}
        }
    }

    fn node(&mut self, node: &Map<String, Value>) {
        if self.outside.is_none() {
            self.outside = row::outside(node);
        }
        let class = node
            .get("class")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let called = match class {
            "FUNCTION" => node
                .get("function_name")
                .and_then(Value::as_str)
                .filter(|name| CLOCK.contains(&name.to_ascii_lowercase().as_str())),
            // DuckDB reads `current_date` and its kin without parentheses as a column that
            // it binds to the function; a column such as `uuid` or `today` is not a call.
            "COLUMN_REF" => match node
                .get("column_names")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
            {
                Some([Value::String(name)]) => Some(name.as_str())
                    .filter(|name| BARE.contains(&name.to_ascii_lowercase().as_str())),
                _ => None,
            },
            "PARAMETER" => {
                self.parameter(node);
                None
            }
            _ => None,
        };
        if let Some(name) = called
            && self.clock.is_none()
        {
            self.clock = Some(name.to_owned());
        }
    }

    /// Records a `$run_date` or `$run_time`, with its place in the text; any other
    /// parameter is malformed (MG-REQ-0804.2).
    fn parameter(&mut self, node: &Map<String, Value>) {
        let identifier = node
            .get("identifier")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let name = match identifier {
            "run_date" => Some(RunParameter::RunDate),
            "run_time" => Some(RunParameter::RunTime),
            _ => None,
        };
        let number = |key: &str| {
            node.get(key)
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
        };
        let span = number("query_location")
            .and_then(|at| at.checked_sub(PREFIX))
            .zip(number("query_location_length"))
            .map(|(start, length)| (start, start + length));
        let written = span.and_then(|(start, end)| self.sql.get(start..end));
        match (name, span, written) {
            (Some(name), Some((start, end)), Some(written))
                if written.strip_prefix('$') == Some(identifier) =>
            {
                self.parameters.push(ExprParameter { start, end, name });
            }
            _ if self.problem.is_none() => {
                let shown = written.unwrap_or(identifier);
                self.problem = Some(format!(
                    "the condition uses the parameter `{shown}`: only `$run_date` and `$run_time` are allowed"
                ));
            }
            _ => {}
        }
    }
}
