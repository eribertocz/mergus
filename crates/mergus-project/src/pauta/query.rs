//! What the SQL of a model reads (`vendor/pauta/spec/1-core.md`, `code`): one query (`T202`) of
//! its inputs, each by its local name, and of functions that read nothing (`T203`). It is the
//! first of the two locks of MG-REQ-0606, and it is on the tree that DuckDB makes of the text,
//! where only what is known is accepted.

mod calls;
mod told;

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::{Text, text};
use mergus_ports::{PortError, SqlParser, message};
use serde_json::{Map, Value};

use super::pivot::{Valued, valued};
use super::{CodeFile, DUCKDB, Declaration, Fault, Rule, comparable};
use crate::LayoutError;
use crate::sql::Position;
use crate::sql::lex::tokens;

/// The queries that change nothing, as the tree names them.
const QUERIES: [&str; 4] = [
    "SELECT_NODE",
    "SET_OPERATION_NODE",
    "RECURSIVE_CTE_NODE",
    "CTE_NODE",
];

/// What a query may read its rows from, as the tree names them.
const SOURCES: [&str; 8] = [
    "BASE_TABLE",
    "SHOW_REF",
    "TABLE_FUNCTION",
    "JOIN",
    "SUBQUERY",
    "EMPTY",
    "EXPRESSION_LIST",
    "PIVOT",
];

/// The SQL of a model, which is one query of its inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    /// The names its text reads each input by, by local name: `Ventas` and `ventas` are one input.
    pub names: BTreeMap<String, BTreeSet<String>>,
    /// Whether only its data say which columns it gives, as in a `PIVOT` without values.
    pub shaped_by_data: bool,
    /// The tree of DuckDB for it.
    pub tree: Value,
}

/// Reads the SQL of `declaration`, parsed by `parser`: the query when nothing is wrong in it, and
/// every rule it breaks otherwise. `declarations` are those of the project, for what an error
/// proposes. `None` without SQL of DuckDB.
///
/// # Errors
///
/// Fails when the parser cannot be reached.
pub fn read_query(
    declaration: &Declaration,
    declarations: &[Declaration],
    parser: &dyn SqlParser,
) -> Result<Option<Result<Query, Vec<Fault>>>, LayoutError> {
    let Some(code) = declaration.code_of(DUCKDB) else {
        return Ok(None);
    };
    let file = &code.file;
    let inputs = declaration.inputs.iter();
    let review = Review {
        file,
        declaration,
        declarations,
        inputs: inputs
            .map(|it| (comparable(&it.local), it.local.as_str()))
            .collect(),
        columns: columns_read(declaration, declarations),
        text: Valued::plain(&file.text),
        visible: Vec::new(),
        names: BTreeMap::new(),
        aliases: BTreeSet::new(),
        faults: Vec::new(),
    };
    review.run(parser).map(Some)
}

/// The names of the columns of the tables `declaration` reads.
fn columns_read(declaration: &Declaration, declarations: &[Declaration]) -> BTreeSet<String> {
    let read = |table: &String| declarations.iter().find(|it| it.name == *table);
    let tables = declaration
        .inputs
        .iter()
        .filter_map(|input| read(&input.table));
    let columns = tables.flat_map(|table| &table.columns);
    columns.map(|column| comparable(&column.name)).collect()
}

/// The tree of `text` that `parser` gives.
fn parse(text: &str, parser: &dyn SqlParser) -> Result<Value, LayoutError> {
    serde_json::from_str(&parser.parse(text)?).map_err(|error| {
        LayoutError::Port(PortError::Failed(message!(
            "project-ports-tree",
            error = error.to_string()
        )))
    })
}

/// Whether `tree` is the error of a text without a tree.
fn is_error(tree: &Value) -> bool {
    tree.get("error").and_then(Value::as_bool) != Some(false)
}

/// Whether `tree` is the error of a text that is not SQL, and not of a statement that is no query.
fn is_not_sql(tree: &Value) -> bool {
    tree.get("error_type").and_then(Value::as_str) == Some("parser")
}

/// The walk over the tree of a query.
struct Review<'a> {
    file: &'a CodeFile,
    declaration: &'a Declaration,
    declarations: &'a [Declaration],
    /// The local name of each input by the form names are compared in.
    inputs: BTreeMap<String, &'a str>,
    columns: BTreeSet<String>,
    text: Valued,
    /// The names that a `WITH` gives and that are seen where the walk is.
    visible: Vec<String>,
    names: BTreeMap<String, BTreeSet<String>>,
    /// The names the query gives to its own columns.
    aliases: BTreeSet<String>,
    faults: Vec<Fault>,
}

impl Review<'_> {
    /// Reads the tree of the text and walks it.
    fn run(mut self, parser: &dyn SqlParser) -> Result<Result<Query, Vec<Fault>>, LayoutError> {
        let mut tree = parse(&self.text.text, parser)?;
        if is_error(&tree)
            && !is_not_sql(&tree)
            && let Some(valued) = valued(&self.file.text)
        {
            tree = parse(&valued.text, parser)?;
            if is_error(&tree) {
                self.unread(&tree, &valued);
                return Ok(Err(self.faults));
            }
            self.text = valued;
        }
        if is_error(&tree) {
            self.not_a_query(&tree);
            return Ok(Err(self.faults));
        }
        let statements = tree.get("statements").and_then(Value::as_array);
        let count = statements.map_or(0, Vec::len);
        if count != 1 {
            let detail = match count {
                0 => text!("project-pauta-no-query"),
                _ => text!("project-pauta-not-one-query"),
            };
            self.fault(Rule::T202, None, detail);
            return Ok(Err(self.faults));
        }
        aliases(&tree, &mut self.aliases);
        self.value(&tree, None);
        if self.faults.is_empty() {
            return Ok(Ok(Query {
                names: self.names,
                shaped_by_data: self.text.is_changed(),
                tree,
            }));
        }
        self.faults
            .sort_by_key(|fault| (fault.line, fault.column, fault.rule));
        self.faults.dedup();
        Ok(Err(self.faults))
    }

    /// Records what is wrong in a text that is not one query: what DuckDB says of it.
    fn not_a_query(&mut self, tree: &Value) {
        let place = tree.get("position").and_then(Value::as_str);
        let at = place.and_then(|place| place.parse().ok());
        let said = tree
            .get("error_message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let first = self.first_word().filter(|_| !is_not_sql(tree));
        let at = at.or(first.as_ref().map(|(_, at)| *at));
        let detail = match first {
            Some((word, _)) => text!("project-pauta-changes", construct = word),
            None => text!("project-pauta-not-sql", error = said),
        };
        self.fault(Rule::T202, at, detail);
    }

    /// The first word of the text, in capitals, and its place.
    fn first_word(&self) -> Option<(String, usize)> {
        let text = &self.file.text;
        let all = tokens(text).unwrap_or_default();
        let mut words = all
            .iter()
            .filter(|it| it.is_significant() && !it.is_symbol(';'));
        words
            .next()
            .map(|it| (it.of(text).to_uppercase(), it.start))
    }

    /// Records that a `PIVOT` without values has parts that cannot be read.
    fn unread(&mut self, tree: &Value, valued: &Valued) {
        let place = tree.get("position").and_then(Value::as_str);
        let at = place.and_then(|place| place.parse().ok());
        let at = at.map(|at| valued.written_at(at));
        self.fault(Rule::T214, at, text!("project-pauta-pivot"));
    }

    /// Records that the byte `at` of the text of the person breaks `rule`.
    fn fault(&mut self, rule: Rule, at: Option<usize>, detail: Text) {
        let place = Position::of(&self.file.text, at.unwrap_or(0));
        self.faults.push(Fault {
            rule,
            path: self.file.path.clone(),
            line: Some(place.line),
            column: Some(place.column),
            detail,
        });
    }

    fn value(&mut self, value: &Value, at: Option<usize>) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| self.value(item, at)),
            Value::Object(node) => self.node(node, at),
            _ => {}
        }
    }

    /// Walks one node, whose nearest place is `at`. The names of its `WITH` are seen in its body
    /// and in those after them; that of a recursive one also in itself.
    fn node(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let at = self.place(node).or(at);
        let outer = self.visible.len();
        let kind = member(node, "type");
        if kind == "RECURSIVE_CTE_NODE" {
            self.visible.push(comparable(member(node, "cte_name")));
        }
        for (name, query) in with(node) {
            self.value(query, at);
            self.visible.push(comparable(name));
        }
        if kind.ends_with("_NODE") && !QUERIES.contains(&kind) {
            let construct = kind.trim_end_matches("_NODE").trim_end_matches("_QUERY");
            self.fault(Rule::T202, at, text!("project-pauta-changes", construct));
        }
        match kind {
            "BASE_TABLE" => self.table(node, at),
            "SHOW_REF" => self.shown(node, at),
            "TABLE_FUNCTION" => self.rows_of(node, at),
            "PIVOT" => self.pivot(node, at),
            _ => self.expression(node, at),
        }
        let walked = node.iter().filter(|(key, _)| *key != "cte_map");
        for (key, child) in walked {
            match key.as_str() {
                "function" if kind == "TABLE_FUNCTION" => self.arguments(child, at),
                "from_table" | "left" | "right" | "source" => {
                    self.source(child, at);
                    self.value(child, at);
                }
                _ => self.value(child, at),
            }
        }
        self.visible.truncate(outer);
    }

    /// Checks that `value`, what a query reads its rows from, is of a known kind.
    fn source(&mut self, value: &Value, at: Option<usize>) {
        let Some(node) = value.as_object().filter(|node| !node.contains_key("class")) else {
            return;
        };
        let kind = member(node, "type");
        if !SOURCES.contains(&kind) && !kind.ends_with("_NODE") {
            let at = self.place(node).or(at);
            self.fault(
                Rule::T214,
                at,
                text!("project-pauta-unknown-construct", construct = kind),
            );
        }
    }

    /// Checks a table: a name that a `WITH` gives, or an input.
    fn table(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let name = member(node, "table_name");
        let parts = [
            member(node, "catalog_name"),
            member(node, "schema_name"),
            name,
        ];
        let own = comparable(name);
        let bare = parts.iter().filter(|part| !part.is_empty()).count() == 1;
        if bare && self.visible.contains(&own) {
            return;
        }
        if bare && let Some(local) = self.inputs.get(&own) {
            let spelled = self.names.entry((*local).to_owned()).or_default();
            spelled.insert(name.to_owned());
            return;
        }
        let at = at.or_else(|| self.after_a_word(name));
        let detail = self.undeclared(&parts);
        self.fault(Rule::T203, at, detail);
    }

    /// Checks what `DESCRIBE`, `SHOW` or `SUMMARIZE` shows: a query, or a table by its name. The
    /// lists of tables and of databases are of the catalog.
    fn shown(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        if node.get("query").is_some_and(Value::is_object) {
            return;
        }
        // The lists have a name that no table can: `"tables"`, its quotes included.
        let name = member(node, "table_name");
        if name.is_empty() || name.starts_with(['"', '_']) && !self.is_known(name) {
            let word = tokens(&self.file.text).unwrap_or_default();
            let show = word
                .iter()
                .find(|token| token.is_word(&self.file.text, "SHOW"));
            let at = at.or(show.map(|token| token.start));
            self.fault(Rule::T203, at, text!("project-pauta-reads-catalog"));
            return;
        }
        self.table(node, at);
    }

    /// Whether `name` is that of an input or of a `WITH`.
    fn is_known(&self, name: &str) -> bool {
        let name = comparable(name);
        self.inputs.contains_key(&name) || self.visible.contains(&name)
    }
}

/// The text of the key `key` of `node`, empty when it has none.
fn member<'a>(node: &'a Map<String, Value>, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The name and the query of each `WITH` of `node`, in order.
fn with(node: &Map<String, Value>) -> impl Iterator<Item = (&str, &Value)> {
    let map = node.get("cte_map").and_then(|ctes| ctes.get("map"));
    let entries = map.and_then(Value::as_array).into_iter().flatten();
    entries.filter_map(|cte| Some((cte.get("key")?.as_str()?, cte.get("value")?)))
}

/// Adds to `found` the names that `value` gives to columns.
fn aliases(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| aliases(item, found)),
        Value::Object(node) => {
            let alias = member(node, "alias");
            if !alias.is_empty() {
                found.insert(comparable(alias));
            }
            node.values().for_each(|child| aliases(child, found));
        }
        _ => {}
    }
}
