//! A walk of the tree of `json_serialize_sql` (MG-REQ-0193): its statements (MG-REQ-0374.1),
//! table functions (MG-REQ-0374.2), base tables (MG-REQ-0374.3, MG-REQ-0373) and functions
//! (MG-REQ-0374.4), and the order of its steps (MG-REQ-0676).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::steps::Located;
use super::{KnownTables, Position, forbidden, is_error};
use crate::{ProjectError, StepError};

/// The only table functions a model may call (MG-REQ-0374.2).
const TABLE_FUNCTIONS: [&str; 3] = ["range", "generate_series", "unnest"];

/// The run parameters, the only parameters a model may name (MG-REQ-0603).
pub(crate) const RUN_PARAMETERS: [&str; 3] = ["run_date", "period_start", "period_end"];

/// The run parameters of type `TIMESTAMPTZ`.
const INSTANTS: [&str; 2] = ["period_start", "period_end"];

/// The functions a model may not call (MG-REQ-0374.4).
const FUNCTIONS: [&str; 4] = ["getenv", "nextval", "currval", "setseed"];

/// The bytes of a text from the first offset to the second, and what the statement Mergus
/// sends has in their place.
pub(crate) type Rewrite = (usize, usize, String);

/// What a walk finds in a model: its problems, and the references that resolve.
pub(crate) struct Checked {
    /// The problems, in walking order.
    pub(crate) problems: Vec<ProjectError>,
    /// The references that resolve, lowercase: a model bare, a raw table as `raw.<table>`;
    /// each with the position of its first occurrence in the text.
    pub(crate) references: BTreeMap<String, Position>,
    /// The named parameters of its statements, in the order DuckDB numbers them
    /// (MG-REQ-0603).
    pub(crate) parameters: Vec<String>,
    /// What the statement Mergus sends has in place of the text: a cast of each occurrence of
    /// a `TIMESTAMPTZ` run parameter, and the schema of each raw table named without it.
    pub(crate) rewrites: Vec<Rewrite>,
}

impl Checked {
    /// A model with `problems` whose tree was not walked.
    pub(crate) fn refused(problems: Vec<ProjectError>) -> Self {
        Self {
            problems,
            references: BTreeMap::new(),
            parameters: Vec::new(),
            rewrites: Vec::new(),
        }
    }
}

/// Returns the problems and the resolved references of the tree `tree` of the text `text` of
/// the model at `path`, whose steps are `steps`; `None` when they cannot be read.
pub(crate) fn check(
    path: &str,
    text: &str,
    tree: &Value,
    known: &KnownTables,
    steps: Option<&[Located]>,
) -> Checked {
    let mut walk = Walk {
        path,
        text,
        known,
        steps: steps.unwrap_or_default(),
        current: 0,
        reads_previous: false,
        ctes: Vec::new(),
        problems: Vec::new(),
        references: BTreeMap::new(),
        rewrites: Vec::new(),
    };
    if is_error(tree) {
        walk.parse_error(tree);
        return walk.finish();
    }
    let statements = tree
        .get("statements")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    match statements {
        [] => walk.problem(None, "no statement".to_owned()),
        [statement] => walk.steps(statement, steps.is_some()),
        [_, second, ..] => {
            let at = walk.first_location(second);
            walk.problem(at, format!("{} statements", statements.len()));
            for statement in statements {
                walk.value(statement, None);
            }
        }
    }
    let mut checked = walk.finish();
    checked.parameters = parameters(statements);
    checked
}

/// The error of `text`, whose tree is `tree`, when it is not exactly one query
/// (MG-REQ-0374.1).
pub(super) fn one_query(path: &str, text: &str, tree: &Value) -> Option<ProjectError> {
    let checked = check(path, text, tree, &KnownTables::default(), None);
    let statements = tree.get("statements").and_then(Value::as_array);
    let one = statements.is_some_and(|statements| statements.len() == 1);
    checked.problems.into_iter().next().filter(|_| !one)
}

/// The named parameters of `statements`, from DuckDB's `named_param_map`, ordered by the
/// number DuckDB gives each.
fn parameters(statements: &[Value]) -> Vec<String> {
    let mut numbered: Vec<(u64, &str)> = statements
        .iter()
        .filter_map(|statement| statement.get("named_param_map").and_then(Value::as_array))
        .flatten()
        .filter_map(|entry| {
            let name = entry.get("key").and_then(Value::as_str)?;
            Some((entry.get("value").and_then(Value::as_u64)?, name))
        })
        .collect();
    numbered.sort_unstable();
    numbered
        .into_iter()
        .map(|(_, name)| name.to_owned())
        .collect()
}

/// The end of the type of every node of a statement that writes inside a query.
const WRITES: &str = "_QUERY_NODE";

/// A common table expression visible at the current node.
pub(super) struct Cte {
    /// Its name, lowercase.
    pub(super) name: String,
    /// The index of the step it is, unless it belongs to one (MG-REQ-0671.1).
    pub(super) step: Option<usize>,
}

/// The state of one walk: the step it is in, and the CTEs visible at the current node.
pub(super) struct Walk<'a> {
    pub(super) path: &'a str,
    pub(super) text: &'a str,
    pub(super) known: &'a KnownTables,
    pub(super) steps: &'a [Located],
    /// The index in `steps` of the step the walk is in.
    pub(super) current: usize,
    /// Whether that step was seen to read the step before it.
    pub(super) reads_previous: bool,
    pub(super) ctes: Vec<Cte>,
    pub(super) problems: Vec<ProjectError>,
    pub(super) references: BTreeMap<String, Position>,
    pub(super) rewrites: Vec<Rewrite>,
}

impl Walk<'_> {
    /// Ends the walk.
    fn finish(self) -> Checked {
        Checked {
            problems: self.problems,
            references: self.references,
            parameters: Vec::new(),
            rewrites: self.rewrites,
        }
    }

    /// Records the error the parser reports, at its position when it gives one
    /// (MG-REQ-0374.1).
    fn parse_error(&mut self, tree: &Value) {
        let message = tree
            .get("error_message")
            .and_then(Value::as_str)
            .unwrap_or("no tree");
        let at = tree
            .get("position")
            .and_then(Value::as_str)
            .and_then(|position| position.parse().ok());
        self.problem(
            at,
            format!("a statement DuckDB does not parse as a SELECT ({message})"),
        );
    }

    /// Walks the only statement of the model step by step (MG-REQ-0671.1): each top-level CTE,
    /// then the query that uses them. `read` says whether the text gave the steps.
    fn steps(&mut self, statement: &Value, read: bool) {
        let node = statement.get("node").and_then(Value::as_object);
        let ctes = node.map(common_tables).unwrap_or_default();
        let one = self.steps.len() == 1;
        let Some(node) = node.filter(|_| one || ctes.len() + 1 == self.steps.len()) else {
            if read {
                self.problem(None, "steps that cannot be read".to_owned());
            }
            return self.value(statement, None);
        };
        if one {
            // No top-level `WITH`: the tables of the query, if any, belong to its one step.
            return self.step(0, |walk, at| walk.value(statement, at));
        }
        for (index, (name, query)) in ctes.into_iter().enumerate() {
            self.step(index, |walk, at| walk.value(query, at));
            self.ctes.push(Cte {
                name: name.to_lowercase(),
                step: Some(index),
            });
        }
        self.step(self.steps.len() - 1, |walk, at| {
            walk.body(node, walk.location(node).or(at));
        });
    }

    /// Walks the step at `index` with `walk`, then checks that it reads the step before it
    /// (MG-REQ-0676.3).
    fn step(&mut self, index: usize, walk: impl FnOnce(&mut Self, Option<usize>)) {
        let Some(located) = self.steps.get(index) else {
            return;
        };
        self.current = index;
        self.reads_previous = false;
        walk(self, Some(located.at));
        if let Some(previous) = index
            .checked_sub(1)
            .and_then(|before| self.steps.get(before))
            && !self.reads_previous
        {
            let at = self.position(Some(located.at));
            self.problems
                .push(ProjectError::Step(StepError::SkipsPrevious {
                    path: self.path.to_owned(),
                    step: located.step.name.clone(),
                    line: at.line,
                    column: at.column,
                    expected: previous.step.name.clone(),
                }));
        }
    }

    /// Walks `value`, whose nearest enclosing location is `at`.
    fn value(&mut self, value: &Value, at: Option<usize>) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| self.value(item, at)),
            Value::Object(node) => self.node(node, at),
            _ => {}
        }
    }

    /// Walks one node of the tree. The CTEs of a query node are visible in its body and in
    /// the CTEs defined after them; a recursive CTE also in itself.
    fn node(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let at = self.location(node).or(at);
        let outer = self.ctes.len();
        if text(node, "type") == "RECURSIVE_CTE_NODE" {
            self.ctes.push(Cte {
                name: text(node, "cte_name").to_lowercase(),
                step: None,
            });
        }
        for (name, query) in common_tables(node) {
            self.value(query, at);
            self.ctes.push(Cte {
                name: name.to_lowercase(),
                step: None,
            });
        }
        self.body(node, at);
        self.ctes.truncate(outer);
    }

    /// Walks `node` without its CTEs.
    fn body(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let mut skipped = "cte_map";
        match text(node, "type") {
            "BASE_TABLE" => self.base_table(node, at),
            "TABLE_FUNCTION" => {
                self.table_function(node, at);
                skipped = "function";
            }
            // A CTE that writes: `INSERT_QUERY_NODE`, `UPDATE_QUERY_NODE`, … (MG-REQ-0308).
            kind if kind.ends_with(WRITES) => {
                self.problem(at, format!("`{}`", kind.trim_end_matches(WRITES)));
            }
            _ if text(node, "class") == "FUNCTION" => self.function(node, at),
            _ if text(node, "class") == "PARAMETER" => self.parameter(node, at),
            _ => {}
        }
        for (key, child) in node {
            if key != skipped && key != "cte_map" {
                self.value(child, at);
            }
        }
    }

    /// Checks a table function (MG-REQ-0374.2), then walks its arguments.
    fn table_function(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let Some(function) = node.get("function").and_then(Value::as_object) else {
            return;
        };
        let name = text(function, "function_name");
        if !TABLE_FUNCTIONS.contains(&name.to_lowercase().as_str()) {
            self.problem(at, format!("table function `{name}`"));
        }
        for child in function.values() {
            self.value(child, at);
        }
    }

    /// Checks a function call (MG-REQ-0374.4).
    fn function(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let name = text(node, "function_name");
        if FUNCTIONS.contains(&name.to_lowercase().as_str()) {
            self.problem(at, format!("function `{name}`"));
        }
    }

    /// Checks a parameter: named, and a run parameter (MG-REQ-0603).
    fn parameter(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let name = text(node, "identifier");
        let position = self.position(at);
        let (path, line, column) = (self.path.to_owned(), position.line, position.column);
        let start = at.unwrap_or(0);
        let end = node
            .get("query_location_length")
            .and_then(Value::as_u64)
            .and_then(|length| usize::try_from(length).ok())
            .and_then(|length| start.checked_add(length));
        let written = end.and_then(|end| self.text.get(start..end));
        if INSTANTS.contains(&name) {
            if let (Some(end), Some(written)) = (end, written) {
                let cast = format!("CAST({written} AS TIMESTAMPTZ)");
                self.rewrites.push((start, end, cast));
            }
        } else if !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()) {
            let written = written.unwrap_or("?");
            self.problems.push(ProjectError::PositionalParameter {
                path,
                line,
                column,
                written: written.to_owned(),
            });
        } else if !RUN_PARAMETERS.contains(&name) {
            self.problems.push(ProjectError::UnknownParameter {
                path,
                line,
                column,
                name: name.to_owned(),
            });
        }
    }

    /// The first location of `value` and of the nodes under it.
    fn first_location(&self, value: &Value) -> Option<usize> {
        match value {
            Value::Array(items) => items.iter().filter_map(|i| self.first_location(i)).min(),
            Value::Object(node) => node
                .values()
                .filter_map(|child| self.first_location(child))
                .chain(self.location(node))
                .min(),
            _ => None,
        }
    }

    /// The byte offset of `node` in the text, when the tree gives one inside the text.
    pub(super) fn location(&self, node: &Map<String, Value>) -> Option<usize> {
        let offset = node.get("query_location").and_then(Value::as_u64)?;
        usize::try_from(offset)
            .ok()
            .filter(|offset| *offset < self.text.len())
    }

    /// The position of the byte offset `at`, or the start of the text.
    pub(super) fn position(&self, at: Option<usize>) -> Position {
        Position::of(self.text, at.unwrap_or(0))
    }

    /// Records the error of MG-REQ-0374 for `construct` at the byte offset `at`.
    fn problem(&mut self, at: Option<usize>, construct: String) {
        let at = self.position(at);
        self.problems.push(forbidden(self.path, at, construct));
    }
}

/// The CTEs of the query node `node`, in order: the name and the query of each.
pub(super) fn common_tables(node: &Map<String, Value>) -> Vec<(&str, &Value)> {
    node.get("cte_map")
        .and_then(|ctes| ctes.get("map"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|cte| Some((cte.get("key")?.as_str()?, cte.get("value")?)))
        .collect()
}

/// The text of the key `key` of `node`, empty when it has none.
pub(super) fn text<'a>(node: &'a Map<String, Value>, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("")
}
