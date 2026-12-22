//! Where the text of one step names the tables it reads, so that a step operation can rewrite
//! the names and leave every other byte (MG-REQ-0377).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::lex::{Token, TokenKind, tokens};
use super::name::unquoted;
use super::resolve::after_a_word;
use super::tree::{common_tables, text as text_of};

/// The bytes of a name in the text of a step.
pub(super) type Span = (usize, usize);

/// One place where a step reads a table that is not one of its own common table expressions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Reference {
    /// The catalog, empty when not written.
    pub(super) catalog: String,
    /// The schema, empty when not written.
    pub(super) schema: String,
    /// The table.
    pub(super) table: String,
    /// The bytes of its whole name.
    pub(super) at: Span,
    /// The bytes of each qualifier that names it, as `sales` in `sales.amount` or `sales.*`,
    /// when it has no alias.
    pub(super) qualifiers: Vec<Span>,
}

/// The references of the step whose text is `text` and whose tree is `tree`, in the order of
/// the text.
pub(super) fn references(text: &str, tree: &Value) -> Vec<Reference> {
    let mut finder = Finder {
        text,
        tokens: tokens(text)
            .unwrap_or_default()
            .into_iter()
            .filter(Token::is_significant)
            .collect(),
        ctes: Vec::new(),
        scopes: Vec::new(),
        found: Vec::new(),
    };
    finder.value(tree);
    let mut found = finder.found;
    found.sort_by_key(|reference| reference.at);
    found.dedup();
    found
}

/// The tables a query names in its `FROM`, by the name its columns use for them, lowercase:
/// the index of the reference, or none for an alias and a common table expression.
type Scope = BTreeMap<String, Option<usize>>;

/// A walk of the tree of one step.
struct Finder<'a> {
    text: &'a str,
    /// The tokens of the text that are neither whitespace nor comments.
    tokens: Vec<Token>,
    /// The common table expressions visible at the current node, lowercase.
    ctes: Vec<String>,
    /// The scopes of the queries around the current node, the innermost last.
    scopes: Vec<Scope>,
    found: Vec<Reference>,
}

impl Finder<'_> {
    fn value(&mut self, value: &Value) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| self.value(item)),
            Value::Object(node) => self.node(node),
            _ => {}
        }
    }

    fn node(&mut self, node: &Map<String, Value>) {
        let outer = self.ctes.len();
        if text_of(node, "type") == "RECURSIVE_CTE_NODE" {
            self.ctes.push(text_of(node, "cte_name").to_lowercase());
        }
        for (name, query) in common_tables(node) {
            self.value(query);
            self.ctes.push(name.to_lowercase());
        }
        let select = text_of(node, "type") == "SELECT_NODE";
        if select {
            let mut scope = Scope::new();
            if let Some(from) = node.get("from_table").and_then(Value::as_object) {
                self.tables(from, &mut scope);
            }
            self.scopes.push(scope);
        }
        match text_of(node, "class") {
            "COLUMN_REF" => self.qualifier(node, 1),
            "STAR" => self.qualifier(node, 0),
            _ => {}
        }
        for (key, child) in node {
            if key != "cte_map" {
                self.value(child);
            }
        }
        if select {
            self.scopes.pop();
        }
        self.ctes.truncate(outer);
    }

    /// Adds the tables of `from`, a `FROM` or a part of it, to `scope` and to what is found.
    fn tables(&mut self, from: &Map<String, Value>, scope: &mut Scope) {
        for part in ["left", "right", "source"] {
            if let Some(part) = from.get(part).and_then(Value::as_object) {
                self.tables(part, scope);
            }
        }
        let alias = text_of(from, "alias").to_lowercase();
        let mut name = alias.clone();
        let mut index = None;
        if text_of(from, "type") == "BASE_TABLE" {
            let added = self.table(from);
            if alias.is_empty() {
                name = text_of(from, "table_name").to_lowercase();
                index = added;
            }
        }
        if !name.is_empty() {
            scope.insert(name, index);
        }
    }

    /// Records the reference of the base table `node` and returns its index, unless it names a
    /// common table expression of the step.
    fn table(&mut self, node: &Map<String, Value>) -> Option<usize> {
        let [catalog, schema, table] =
            ["catalog_name", "schema_name", "table_name"].map(|key| text_of(node, key).to_owned());
        let parts = [&catalog, &schema, &table];
        let parts = parts.into_iter().filter(|part| !part.is_empty()).count();
        if parts == 1 && self.ctes.contains(&table.to_lowercase()) {
            return None;
        }
        let places: Vec<Span> = match location(node) {
            Some(start) => {
                let names = self.names_at(start);
                let last = names.get(parts.checked_sub(1)?)?;
                vec![(start, last.end)]
            }
            None => after_a_word(self.text, &self.tokens, &table)
                .iter()
                .map(|token| (token.start, token.end))
                .collect(),
        };
        let index = self.found.len();
        self.found.extend(places.into_iter().map(|at| Reference {
            catalog: catalog.clone(),
            schema: schema.clone(),
            table: table.clone(),
            at,
            qualifiers: Vec::new(),
        }));
        (index < self.found.len()).then_some(index)
    }

    /// Records the qualifier of the column or the star `node`, whose own name is its last
    /// `own` parts.
    fn qualifier(&mut self, node: &Map<String, Value>, own: usize) {
        let Some(start) = location(node) else {
            return;
        };
        let names = self.names_at(start);
        let written = names.len().saturating_sub(own);
        let name = |index: usize| {
            names
                .get(index)
                .filter(|_| index < written)
                .map(|token| unquoted(token.of(self.text)).to_lowercase())
        };
        let Some(first) = name(0) else {
            return;
        };
        for scope in self.scopes.iter().rev() {
            if let Some(index) = scope.get(&first) {
                return self.qualifies(*index, start, names.first().map(|token| token.end));
            }
            let second = name(1).and_then(|second| scope.get(&second).copied().flatten());
            let schema = second.and_then(|index| self.found.get(index));
            if schema.is_some_and(|reference| reference.schema.to_lowercase() == first) {
                return self.qualifies(second, start, names.get(1).map(|token| token.end));
            }
        }
    }

    /// Adds the bytes from `start` to `end` to the qualifiers of the reference at `index`.
    fn qualifies(&mut self, index: Option<usize>, start: usize, end: Option<usize>) {
        if let (Some(reference), Some(end)) = (index.and_then(|i| self.found.get_mut(i)), end)
            && !reference.qualifiers.contains(&(start, end))
        {
            reference.qualifiers.push((start, end));
        }
    }

    /// The names written with dots between them from the byte `start` on.
    fn names_at(&self, start: usize) -> Vec<Token> {
        let from = self.tokens.partition_point(|token| token.start < start);
        let mut names = Vec::new();
        for pair in self.tokens[from..].chunks(2) {
            let is_name = |token: &&Token| {
                matches!(
                    token.kind,
                    TokenKind::Word | TokenKind::Quoted | TokenKind::Literal
                )
            };
            let Some(name) = pair.first().filter(is_name) else {
                break;
            };
            names.push(*name);
            if !pair.get(1).is_some_and(|dot| dot.is_symbol('.')) {
                break;
            }
        }
        names
    }
}

/// The byte offset of `node` in the text, when the tree gives one.
fn location(node: &Map<String, Value>) -> Option<usize> {
    let offset = node.get("query_location").and_then(Value::as_u64)?;
    usize::try_from(offset).ok().filter(|at| *at < usize::MAX)
}
