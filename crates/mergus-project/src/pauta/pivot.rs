//! A `PIVOT` without its values, which DuckDB gives no tree of (MG-REQ-0606.2): the text to read
//! in its place has a value for each `ON`, and says where each byte of it was written.

use crate::sql::lex::{Token, tokens};

/// What stands for the values that only the data give.
const VALUE: &str = " IN ('')";

/// The words that end the list of an `ON`.
const AFTER_ON: [&str; 6] = ["USING", "GROUP", "ORDER", "LIMIT", "OFFSET", "FROM"];

/// A text whose `PIVOT`s all have values, and what was put in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Valued {
    pub(super) text: String,
    /// The place in `text` and the length of each part that the person did not write, in order.
    added: Vec<(usize, usize)>,
}

impl Valued {
    /// The text as the person wrote it.
    pub(super) fn plain(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            added: Vec::new(),
        }
    }

    /// The place in what the person wrote of the byte `at` of [`Self::text`].
    pub(super) fn written_at(&self, at: usize) -> usize {
        let before = self.added.iter();
        at - before
            .map(|(start, length)| (*length).min(at.saturating_sub(*start)))
            .sum::<usize>()
    }

    /// Whether some `PIVOT` has its columns from the data.
    pub(super) fn is_changed(&self) -> bool {
        !self.added.is_empty()
    }
}

/// `text` with a value for each `ON` of a `PIVOT` statement that has none; `None` when no `PIVOT`
/// starts a query in it.
pub(super) fn valued(text: &str) -> Option<Valued> {
    let all = tokens(text)?;
    let found: Vec<Token> = all.into_iter().filter(Token::is_significant).collect();
    let mut places: Vec<(usize, &str)> = Vec::new();
    let pivots = statements(text, &found);
    pivots.first()?;
    for at in pivots {
        let Some(on) = next_word(text, &found, at, &["ON"]) else {
            continue;
        };
        for item in items(text, &found[on + 1..]) {
            let (Some(first), Some(last)) = (item.first(), item.last()) else {
                continue;
            };
            if next_word(text, item, 0, &["IN"]).is_none() {
                places.push((first.start, "("));
                places.push((last.end, ")"));
                places.push((last.end, VALUE));
            }
        }
    }
    places.sort_by_key(|(at, _)| *at);
    let mut valued = Valued::default();
    let mut copied = 0;
    for (at, put) in places {
        valued.text.push_str(text.get(copied..at)?);
        valued.added.push((valued.text.len(), put.len()));
        valued.text.push_str(put);
        copied = at;
    }
    valued.text.push_str(text.get(copied..)?);
    Some(valued)
}

/// The places in `tokens` of the word `PIVOT` where it starts a query, and is not the `PIVOT`
/// after a table, which always has values.
fn statements(text: &str, tokens: &[Token]) -> Vec<usize> {
    let mut found = Vec::new();
    // For each parenthesis open, whether its query already began.
    let mut began = vec![false];
    for (at, token) in tokens.iter().enumerate() {
        let is = |words: &[&str]| words.iter().any(|word| token.is_word(text, word));
        if token.is_symbol('(') {
            began.push(false);
        } else if token.is_symbol(')') {
            began.pop();
        } else if token.is_symbol(';') || is(&["UNION", "EXCEPT", "INTERSECT"]) {
            began.iter_mut().rev().take(1).for_each(|it| *it = false);
        } else if is(&["SELECT", "FROM", "VALUES", "TABLE"]) {
            began.iter_mut().rev().take(1).for_each(|it| *it = true);
        } else if is(&["PIVOT", "PIVOT_WIDER"]) && began.last() == Some(&false) {
            found.push(at);
            began.iter_mut().rev().take(1).for_each(|it| *it = true);
        }
    }
    found
}

/// The place of the first of `words` in `tokens` from `from` that no parenthesis holds, before
/// the one that closes them.
fn next_word(text: &str, tokens: &[Token], from: usize, words: &[&str]) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, token) in tokens.iter().enumerate().skip(from) {
        if opens(token) {
            depth += 1;
        } else if closes(token) {
            depth = depth.checked_sub(1)?;
        } else if depth == 0 {
            if token.is_symbol(';') {
                return None;
            }
            if words.iter().any(|word| token.is_word(text, word)) {
                return Some(at);
            }
        }
    }
    None
}

/// The expressions separated by commas that `tokens` starts with, up to the end of the `ON`.
fn items<'a>(text: &str, tokens: &'a [Token]) -> Vec<&'a [Token]> {
    let mut found = Vec::new();
    let (mut depth, mut start) = (0_usize, 0);
    let mut end = tokens.len();
    for (at, token) in tokens.iter().enumerate() {
        if opens(token) {
            depth += 1;
        } else if closes(token) {
            if depth == 0 {
                end = at;
                break;
            }
            depth -= 1;
        } else if depth == 0 {
            let ends = AFTER_ON.iter().any(|word| token.is_word(text, word));
            if ends || token.is_symbol(';') {
                end = at;
                break;
            }
            if token.is_symbol(',') {
                found.push(&tokens[start..at]);
                start = at + 1;
            }
        }
    }
    found.push(&tokens[start..end]);
    found
}

fn opens(token: &Token) -> bool {
    ['(', '[', '{']
        .iter()
        .any(|symbol| token.is_symbol(*symbol))
}

fn closes(token: &Token) -> bool {
    [')', ']', '}']
        .iter()
        .any(|symbol| token.is_symbol(*symbol))
}

#[cfg(test)]
mod tests {
    use super::valued;

    fn read(text: &str) -> String {
        valued(text).map_or_else(|| text.to_owned(), |valued| valued.text)
    }

    #[test]
    fn mg_req_0606_2_a_pivot_without_values_is_read_with_one() {
        let cases = [
            (
                "PIVOT cities ON year USING sum(p) GROUP BY country",
                "PIVOT cities ON (year) IN ('') USING sum(p) GROUP BY country",
            ),
            (
                "WITH a AS (SELECT 1) PIVOT a ON x || '_' || y, z;",
                "WITH a AS (SELECT 1) PIVOT a ON (x || '_' || y) IN (''), (z) IN ('');",
            ),
            (
                "SELECT * FROM (PIVOT (SELECT * FROM t JOIN u ON t.a = u.a) ON f(a, b)) AS p",
                "SELECT * FROM (PIVOT (SELECT * FROM t JOIN u ON t.a = u.a) ON (f(a, b)) IN ('')) AS p",
            ),
            (
                "SELECT 1 AS a UNION ALL BY NAME PIVOT t ON a",
                "SELECT 1 AS a UNION ALL BY NAME PIVOT t ON (a) IN ('')",
            ),
            ("SELECT 1; PIVOT t ON a", "SELECT 1; PIVOT t ON (a) IN ('')"),
        ];
        for (written, read_as) in cases {
            assert_eq!(read(written), read_as);
        }
    }

    #[test]
    fn mg_req_0606_2_a_pivot_with_values_and_other_queries_are_read_as_they_are() {
        let cases = [
            "PIVOT cities ON year IN (2000, 2010) USING sum(p)",
            "SELECT * FROM t PIVOT (sum(x) FOR y IN (1, 2)) AS p JOIN u ON p.a = u.a",
            "UNPIVOT t ON a, b INTO NAME n VALUE v",
            "SELECT 'PIVOT t ON x' AS pivoted -- PIVOT t ON y",
        ];
        for written in cases {
            assert_eq!(read(written), written);
        }
        assert_eq!(valued("PIVOT t ON 'x"), None);
    }

    #[test]
    fn mg_req_0630_1_a_place_in_the_text_read_is_the_one_of_the_editor() {
        let written = "PIVOT t ON a, b USING sum(c)";
        let valued = valued(written).unwrap();
        for name in ["t ON", "a", "b", "sum"] {
            let at = valued.text.find(name).unwrap();
            assert!(written[valued.written_at(at)..].starts_with(name.split(' ').next().unwrap()));
        }
        // What was added is where the person has nothing.
        let added = valued.text.find("IN ('')").unwrap();
        assert_eq!(valued.written_at(added), "PIVOT t ON a".len());
    }
}
