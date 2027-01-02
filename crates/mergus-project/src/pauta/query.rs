//! What the SQL of a model reads (`vendor/pauta/spec/1-core.md`, `code`): one query (`T202`) of
//! its inputs, each by its local name, and of functions that read nothing (`T203`). It is the
//! first of the two locks of MG-REQ-0606, and it is on the tree that DuckDB makes of the text,
//! where only what is known is accepted.

mod calls;
mod made;
mod told;
mod tree;

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::{Text, text};
use mergus_ports::SqlParser;
use serde_json::{Map, Value};

use super::pivot::{Valued, valued};
use tree::{aliases, is_bare, is_error, is_not_sql, member, parse};

use super::{CodeFile, DUCKDB, Declaration, Fault, Input, Rule, comparable};
use crate::LayoutError;
use crate::sql::lex::tokens;
use crate::sql::{Position, WithNames};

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
    /// The line of its first part whose rows come from no table, as those of `VALUES` or `range`.
    pub made: Option<usize>,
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
        declared: &declaration.inputs,
        is_of_check: declaration.is_of_check(),
        declarations,
        inputs: inputs
            .map(|it| (comparable(&it.local), it.local.as_str()))
            .collect(),
        columns: columns_read(declaration, declarations),
        text: Valued::plain(&file.text),
        visible: WithNames::default(),
        names: BTreeMap::new(),
        aliases: BTreeSet::new(),
        made: None,
        faults: Vec::new(),
        is_drafted: false,
    };
    review.run(parser).map(Some)
}

/// Reads the SQL of `file`, which no declaration names, as [`read_query`] does: each table that it
/// names is an input with that name (MG-REQ-0609.1). `declarations` are those of the project.
///
/// # Errors
///
/// Fails when the parser cannot be reached.
pub fn read_names(
    file: &CodeFile,
    declarations: &[Declaration],
    parser: &dyn SqlParser,
) -> Result<Result<Query, Vec<Fault>>, LayoutError> {
    let review = Review {
        file,
        declared: &[],
        is_of_check: false,
        declarations,
        inputs: BTreeMap::new(),
        columns: BTreeSet::new(),
        text: Valued::plain(&file.text),
        visible: WithNames::default(),
        names: BTreeMap::new(),
        aliases: BTreeSet::new(),
        made: None,
        faults: Vec::new(),
        is_drafted: true,
    };
    review.run(parser)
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

/// The walk over the tree of a query.
struct Review<'a> {
    file: &'a CodeFile,
    /// The inputs of the declaration.
    declared: &'a [Input],
    /// Whether it is the query of a check.
    is_of_check: bool,
    declarations: &'a [Declaration],
    /// The local name of each input by the form names are compared in.
    inputs: BTreeMap<String, &'a str>,
    columns: BTreeSet<String>,
    text: Valued,
    /// The names that a `WITH` gives and that are seen where the walk is.
    visible: WithNames,
    names: BTreeMap<String, BTreeSet<String>>,
    /// The names the query gives to its own columns.
    aliases: BTreeSet<String>,
    /// The first place of a part whose rows come from no table.
    made: Option<usize>,
    faults: Vec<Fault>,
    /// Whether the text has no declaration yet, so that what it names is an input.
    is_drafted: bool,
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
                made: self.made.map(|at| Position::of(&self.file.text, at).line),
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

    /// Walks one node, whose nearest place is `at`.
    fn node(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let at = self.place(node).or(at);
        let kind = member(node, "type");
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
        if made::is_made(node) {
            let own = self.place(node).or_else(|| self.place_inside(node));
            let at = own.or(at).unwrap_or(0);
            self.made = Some(self.made.map_or(at, |first| first.min(at)));
        }
        let mut visible = std::mem::take(&mut self.visible);
        visible.each(node, |visible, key, child| {
            std::mem::swap(&mut self.visible, visible);
            match key {
                "function" if kind == "TABLE_FUNCTION" => self.arguments(child, at),
                "from_table" | "left" | "right" | "source" => {
                    self.source(child, at);
                    self.value(child, at);
                }
                _ => self.value(child, at),
            }
            std::mem::swap(&mut self.visible, visible);
        });
        self.visible = visible;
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
        if !is_bare(node) || !self.visible.give(member(node, "table_name")) {
            self.input(node, at);
        }
    }

    /// Checks a table that no `WITH` gives.
    fn input(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let name = member(node, "table_name");
        if is_bare(node)
            && let Some(local) = self.inputs.get(&comparable(name))
        {
            let spelled = self.names.entry((*local).to_owned()).or_default();
            spelled.insert(name.to_owned());
            return;
        }
        if self.is_drafted && is_bare(node) && !name.is_empty() {
            let mut known = self.names.keys();
            let known = known.find(|it| comparable(it) == comparable(name));
            let local = known.cloned().unwrap_or_else(|| name.to_owned());
            self.names.entry(local).or_default().insert(name.to_owned());
            return;
        }
        let at = at.or_else(|| self.after_a_word());
        let detail = self.undeclared(&[
            member(node, "catalog_name"),
            member(node, "schema_name"),
            name,
        ]);
        self.fault(Rule::T203, at, detail);
    }

    /// Checks what `DESCRIBE`, `SHOW` or `SUMMARIZE` shows: a query, or a table by its name. The
    /// lists of tables and of databases are of the catalog. `SHOW` finds a table in the catalog
    /// alone: it does not see those of a `WITH`.
    fn shown(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        if node.get("query").is_some_and(Value::is_object) {
            return;
        }
        // The lists have a name that no table can: `"tables"`, its quotes included.
        let name = member(node, "table_name");
        if name.is_empty() || name.starts_with(['"', '_']) && !self.is_input(name) {
            let word = tokens(&self.file.text).unwrap_or_default();
            let show = word
                .iter()
                .find(|token| token.is_word(&self.file.text, "SHOW"));
            let at = at.or(show.map(|token| token.start));
            self.fault(Rule::T203, at, text!("project-pauta-reads-catalog"));
            return;
        }
        self.input(node, at);
    }

    /// Whether `name` is that of an input.
    fn is_input(&self, name: &str) -> bool {
        self.inputs.contains_key(&comparable(name))
    }
}
