//! The `sql-concatenation` check: SQL text built with formatting macros, or by joining pieces
//! with `.concat()` or `.join(..)` (MG-REQ-0184).
//!
//! It sees the pieces written in an array or a `vec!` that the call ends, or in the separator of
//! `.join(..)`. An array that a variable holds is out of its sight: there the type of the
//! statement stops the text (MG-REQ-0151).

use super::{File, Finding, extension};
use mergus_repo::lexer::{self, Kind, Token};

/// The formatting macros whose literals are checked.
const MACROS: [&str; 4] = ["format", "write", "writeln", "concat"];

/// The SQL keywords a checked literal starts with.
const KEYWORDS: [&str; 11] = [
    "SELECT", "INSERT", "UPDATE", "DELETE", "MERGE", "CREATE", "DROP", "ALTER", "WITH", "COPY",
    "ATTACH",
];

/// The words, in capitals, that make a piece SQL wherever they are in it.
const CLAUSES: [&str; 11] = [
    "FROM",
    "WHERE",
    "JOIN",
    "VALUES",
    "HAVING",
    "TABLE",
    "VIEW",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "RETURNING",
];

/// Reports every SQL literal with a `{` placeholder passed to a formatting macro, and every SQL
/// text joined from pieces.
pub(super) fn findings(file: &File) -> Vec<Finding> {
    let Some(text) = &file.text else {
        return Vec::new();
    };
    if extension(&file.path) != Some("rs") {
        return Vec::new();
    }
    let tokens = lexer::tokens(text);
    let mut findings = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let Kind::Word(word) = &token.kind else {
            continue;
        };
        if matches!(word.as_str(), "concat" | "join") {
            let (before, after) = tokens.split_at(index);
            if joins_sql(before, after.get(1..).unwrap_or_default()) {
                let message = "SQL text joined from pieces: build it with `sql!` (MG-REQ-0184)";
                findings.push(file.finding(token.line, "sql-concatenation", message.to_owned()));
            }
        }
        let is_macro = matches!(
            tokens.get(index + 1),
            Some(Token {
                kind: Kind::Punct('!'),
                ..
            })
        );
        if !MACROS.contains(&word.as_str()) || !is_macro {
            continue;
        }
        for (literal, line) in arguments(tokens.get(index + 2..).unwrap_or_default()) {
            if is_formatted_sql(literal) {
                let message = "SQL literal with a `{` placeholder: bind values as parameters \
                               (MG-REQ-0184)";
                findings.push(file.finding(line, "sql-concatenation", message.to_owned()));
            }
        }
    }
    findings
}

/// Returns the string literals passed directly to a macro whose opening delimiter starts
/// `rest`, with their lines.
fn arguments(rest: &[Token]) -> Vec<(&str, usize)> {
    let mut literals = Vec::new();
    let mut depth = 0_usize;
    for token in rest {
        match &token.kind {
            Kind::Punct('(' | '[' | '{') => depth += 1,
            Kind::Punct(')' | ']' | '}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            Kind::Str(text) if depth == 1 => literals.push((text.as_str(), token.line)),
            _ if depth == 0 => break,
            _ => {}
        }
    }
    literals
}

/// Returns whether a literal starts with an SQL keyword, ignoring case, and holds a
/// placeholder: a `{` that is not the escaped brace `{{`.
fn is_formatted_sql(literal: &str) -> bool {
    let start = literal.trim_start();
    let is_sql = KEYWORDS.iter().any(|keyword| {
        start
            .get(..keyword.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(keyword))
    });
    is_sql && literal.replace("{{", "").contains('{')
}

/// Returns whether a call of `.concat` or `.join`, whose name is between `before` and `after`,
/// builds SQL: its separator is SQL, or its array holds a piece of SQL and one that is not a
/// literal.
fn joins_sql(before: &[Token], after: &[Token]) -> bool {
    let (Some((dot, before)), Some(open)) = (before.split_last(), after.first()) else {
        return false;
    };
    if !is_punct(dot, '.') || !is_punct(open, '(') {
        return false;
    }
    let separates = |(literal, _): &(&str, usize)| {
        words(literal).any(|word| CLAUSES.contains(&word) || matches!(word, "AND" | "SELECT"))
    };
    if arguments(after).iter().any(separates) {
        return true;
    }
    let array = array(before).unwrap_or_default();
    let varies = array
        .iter()
        .any(|token| matches!(token.kind, Kind::Word(_)));
    varies && arguments(array).iter().any(|(piece, _)| is_piece(piece))
}

/// Returns the array literal, with its brackets, that the method calls at the end of `tokens`
/// start from.
fn array(tokens: &[Token]) -> Option<&[Token]> {
    let mut rest = tokens;
    loop {
        let last = rest.last()?;
        if is_punct(last, ']') {
            return rest.get(opening(rest)?..);
        }
        if !is_punct(last, ')') {
            return None;
        }
        // A method and its arguments: its name follows a dot, with or without a turbofish.
        rest = rest.get(..opening(rest)?)?;
        if rest.last().is_some_and(|token| is_punct(token, '>')) {
            let types = rest.iter().rposition(|token| is_punct(token, '.'))?;
            rest = rest.get(..types + 2)?;
        }
        let [before @ .., dot, name] = rest else {
            return None;
        };
        if !is_punct(dot, '.') || !matches!(name.kind, Kind::Word(_)) {
            return None;
        }
        rest = before;
    }
}

/// Returns the index of the delimiter that opens the one at the end of `tokens`.
fn opening(tokens: &[Token]) -> Option<usize> {
    let mut depth = 0_usize;
    for (index, token) in tokens.iter().enumerate().rev() {
        match &token.kind {
            Kind::Punct(')' | ']' | '}') => depth += 1,
            Kind::Punct('(' | '[' | '{') => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn is_punct(token: &Token, punct: char) -> bool {
    token.kind == Kind::Punct(punct)
}

/// Returns whether `piece` is SQL: it starts with an SQL keyword, ignoring case, or holds a
/// word of [`CLAUSES`]. A keyword before a backtick, which SQL does not use, starts a message.
fn is_piece(piece: &str) -> bool {
    let mut words = words(piece);
    let first = words.next().unwrap_or_default();
    let quoted = piece
        .split_whitespace()
        .nth(1)
        .is_some_and(|second| second.starts_with('`'));
    let starts = KEYWORDS
        .iter()
        .any(|keyword| first.eq_ignore_ascii_case(keyword));
    starts && !quoted
        || std::iter::once(first)
            .chain(words)
            .any(|word| CLAUSES.contains(&word))
}

/// The words of a literal: its runs of letters, digits and `_`.
fn words(literal: &str) -> impl Iterator<Item = &str> {
    literal
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::super::SQL_CONCATENATION;
    use super::super::tests::{fixture_findings, repository_findings};

    const MESSAGE: &str = "sql-concatenation: SQL literal with a `{` placeholder: bind values as parameters (MG-REQ-0184)";

    #[test]
    fn mg_req_0184_formatted_sql_fails() {
        let expected: Vec<String> = [3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 16, 20, 22]
            .iter()
            .map(|line| format!("lib.rs:{line}: {MESSAGE}"))
            .collect();
        assert_eq!(fixture_findings(SQL_CONCATENATION, "formatted"), expected);
    }

    #[test]
    fn mg_req_0184_unformatted_sql_passes() {
        assert_eq!(
            fixture_findings(SQL_CONCATENATION, "clean"),
            Vec::<String>::new()
        );
    }

    /// The waiver ended in phase 0.9 (MG-REQ-0151.3).
    #[test]
    fn mg_req_0184_a_waived_literal_fails() {
        assert_eq!(
            fixture_findings(SQL_CONCATENATION, "waived"),
            [format!("lib.rs:3: {MESSAGE}")]
        );
    }

    #[test]
    fn mg_req_0184_sql_joined_from_pieces_fails() {
        let message = "SQL text joined from pieces: build it with `sql!` (MG-REQ-0184)";
        let expected: Vec<String> = [3, 4, 5, 6, 7, 12, 13, 15, 16, 17, 18, 19]
            .iter()
            .map(|line| format!("lib.rs:{line}: sql-concatenation: {message}"))
            .collect();
        assert_eq!(fixture_findings(SQL_CONCATENATION, "joined"), expected);
    }

    #[test]
    fn mg_req_0184_other_joined_text_passes() {
        assert_eq!(
            fixture_findings(SQL_CONCATENATION, "joined-clean"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn mg_req_0184_this_repository_passes() {
        assert_eq!(repository_findings(SQL_CONCATENATION), Vec::<String>::new());
    }
}
