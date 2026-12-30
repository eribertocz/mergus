//! What is said of a table that a query reads and its declaration does not have, and where.

use mergus_contracts::{Text, text};
use serde_json::{Map, Value};

use super::Review;
use crate::names::closest_name;
use crate::pauta::{Declaration, comparable};
use crate::sql::lex::{Token, TokenKind, tokens};
use crate::sql::unquoted;

/// The words that a table follows whose place the tree does not give.
const BEFORE_A_TABLE: [&str; 3] = ["DESCRIBE", "SHOW", "SUMMARIZE"];

impl Review<'_> {
    /// The error of the table with the `parts` of its name, which is no input: it proposes the
    /// tables of the project with that name and the line of `inputs` that is missing.
    pub(super) fn undeclared(&self, parts: &[&str; 3]) -> Text {
        let written: Vec<&str> = parts
            .iter()
            .copied()
            .filter(|part| !part.is_empty())
            .collect();
        let (name, table) = (written.join("."), comparable(parts[2]));
        // Its schema has dots, or it is the name of a table in the store, which says where it is.
        let own = [name.clone(), parts[1..].join(".")].map(|own| comparable(&own));
        let tables = self.declarations.iter();
        let mut tables: Vec<&Declaration> = tables
            .filter(|it| comparable(it.table()) == table)
            .collect();
        if let Some(same) = tables
            .iter()
            .position(|it| own.contains(&comparable(&it.name)))
        {
            tables = vec![tables[same]];
        }
        let local = parts[2];
        if tables.is_empty() {
            let closest = closest_name(&table, self.inputs.keys().map(String::as_str));
            return text!("project-pauta-undeclared", name)
                .suggesting(closest.and_then(|it| self.inputs.get(it).copied()));
        }
        let lines: Vec<String> = tables
            .iter()
            .map(|it| format!("`{local}: {}`", it.name))
            .collect();
        let reads = |table: &&Declaration| {
            let mut inputs = self.declaration.inputs.iter();
            let input = inputs.find(|input| comparable(&input.table) == comparable(&table.name))?;
            Some(input.local.as_str())
        };
        if written.len() > 1
            && let Some(local) = tables.iter().find_map(reads)
        {
            return text!("project-pauta-whole-name", name, local);
        }
        text!(
            "project-pauta-undeclared-table",
            name,
            lines = lines.join(", ")
        )
    }

    /// The place of `node` in the text of the person.
    pub(super) fn place(&self, node: &Map<String, Value>) -> Option<usize> {
        let at = node.get("query_location").and_then(Value::as_u64)?;
        let at = usize::try_from(at).ok()?;
        (at < self.text.text.len()).then(|| self.text.written_at(at))
    }

    /// The place of the name `table` after one of [`BEFORE_A_TABLE`].
    pub(super) fn after_a_word(&self, table: &str) -> Option<usize> {
        let text = &self.file.text;
        let all = tokens(text)?;
        let found: Vec<&Token> = all.iter().filter(|token| token.is_significant()).collect();
        found.windows(2).find_map(|pair| {
            let [word, name] = pair else { return None };
            let shows = BEFORE_A_TABLE.iter().any(|it| word.is_word(text, it));
            let is_name = matches!(name.kind, TokenKind::Word | TokenKind::Quoted);
            let named = is_name && unquoted(name.of(text)).eq_ignore_ascii_case(table);
            (shows && named).then_some(name.start)
        })
    }
}
