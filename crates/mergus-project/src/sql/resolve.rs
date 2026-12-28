//! What the name of a table in a step means (MG-REQ-0676): an earlier step, a model, or a raw
//! table or a seed, in that order.

use mergus_contracts::text;
use serde_json::{Map, Value};

use super::lex::{Token, TokenKind, tokens};
use super::name::{identifier, unquoted};
use super::steps::Located;
use super::tree::{Walk, text};
use super::{Position, forbidden};
use crate::names::{closest_within, is_valid_name};
use crate::{ProjectError, StepError};

/// The most edits between a name and the known name an error suggests for it
/// (MG-REQ-0676.4).
const SUGGESTED_EDITS: usize = 3;

/// The words a table follows whose place the tree does not give.
const BEFORE_A_TABLE: [&str; 4] = ["TABLE", "DESCRIBE", "SUMMARIZE", "SHOW"];

impl Walk<'_> {
    /// Checks a base-table reference (MG-REQ-0374.3): it names, in this order, a visible CTE
    /// or step, a model, or a raw table or a seed (MG-REQ-0676.1).
    pub(super) fn base_table(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let (catalog, schema, table) = (
            text(node, "catalog_name"),
            text(node, "schema_name"),
            text(node, "table_name"),
        );
        let lowered = table.to_lowercase();
        let bare = catalog.is_empty() && schema.is_empty();
        if bare && let Some(cte) = self.ctes.iter().rev().find(|cte| cte.name == lowered) {
            self.reads_previous |= cte.step.is_some_and(|step| step + 1 == self.current);
            return;
        }
        let at = self.position(at);
        if let Some(name) = self.known.resolve(catalog, schema, table) {
            if bare && name != lowered {
                self.qualify(node, table);
            }
            self.references
                .entry(name)
                .and_modify(|first| *first = (*first).min(at))
                .or_insert(at);
        } else if bare && let Some(problem) = self.not_before(&lowered, at) {
            self.problems.push(ProjectError::Step(problem));
        } else if !is_valid_name(&lowered) && !(bare && lowered.starts_with("_step")) {
            let construct = text!("project-table-named", table);
            self.problems.push(forbidden(self.path, at, construct));
        } else {
            self.unknown([catalog, schema, table], at);
        }
    }

    /// Records the error of a reference that names nothing, its parts being a catalog, a schema
    /// and a table (MG-REQ-0307), with the closest name a step may read (MG-REQ-0676.4).
    fn unknown(&mut self, parts: [&str; 3], at: Position) {
        let named: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        let name = named.join(".");
        let earlier = self.steps.iter().take(self.current);
        let names: Vec<String> = earlier
            .map(|located| located.step.name.clone())
            .chain(self.known.names(named.len() > 1))
            .collect();
        let given = name.to_lowercase();
        let suggestion = closest_within(&given, names.iter().map(String::as_str), SUGGESTED_EDITS);
        self.problems.push(ProjectError::UnknownReference {
            path: self.path.to_owned(),
            line: at.line,
            column: at.column,
            suggestion: suggestion.map(str::to_owned),
            name,
        });
    }

    /// The error of a reference at `at` to `name`, lowercase, when it is the current step or a
    /// later one (MG-REQ-0676.3).
    fn not_before(&self, name: &str, at: Position) -> Option<StepError> {
        let named = |located: &&Located| located.step.name.to_lowercase() == name;
        let later = self.steps.iter().skip(self.current).find(named)?;
        let previous = self.current.checked_sub(1).and_then(|i| self.steps.get(i));
        Some(StepError::NotBefore {
            path: self.path.to_owned(),
            step: self.steps.get(self.current)?.step.name.clone(),
            line: at.line,
            column: at.column,
            name: later.step.name.clone(),
            expected: previous.map(|located| located.step.name.clone()),
        })
    }

    /// Records that the statement Mergus sends names the raw table or seed `table`, which
    /// `node` names without its schema, as `raw.<table>` (MG-REQ-0676.1).
    fn qualify(&mut self, node: &Map<String, Value>, table: &str) {
        let tokens = tokens(self.text).unwrap_or_default();
        let named: Vec<Token> = match self.location(node) {
            Some(start) => tokens
                .into_iter()
                .filter(|token| token.start == start)
                .collect(),
            None => after_a_word(self.text, &tokens, table),
        };
        for token in named {
            let written = match token.kind {
                TokenKind::Literal => identifier(table),
                _ => token.of(self.text).to_owned(),
            };
            self.rewrites
                .push((token.start, token.end, format!("raw.{written}")));
        }
    }
}

/// The tokens of `text` that name `table` after a word of [`BEFORE_A_TABLE`].
pub(super) fn after_a_word(text: &str, tokens: &[Token], table: &str) -> Vec<Token> {
    let significant: Vec<&Token> = tokens
        .iter()
        .filter(|token| token.is_significant())
        .collect();
    significant
        .windows(2)
        .filter_map(|pair| match pair {
            [word, name]
                if BEFORE_A_TABLE
                    .iter()
                    .any(|before| word.is_word(text, before))
                    && unquoted(name.of(text)).eq_ignore_ascii_case(table) =>
            {
                Some(**name)
            }
            _ => None,
        })
        .collect()
}
