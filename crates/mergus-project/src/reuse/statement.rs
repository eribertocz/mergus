//! The `CREATE MACRO` statements of a macro file, as they are written. DuckDB gives the body of
//! a macro back, but not the default values of its parameters, so the hash of a macro is that
//! of its own statement (MG-REQ-0644.2).

use crate::sql::lex::{Token, TokenKind, tokens};

/// The words DuckDB allows between `CREATE` and `MACRO`.
const MODIFIERS: [&str; 4] = ["or", "replace", "temp", "temporary"];

/// The statements of one macro file.
pub(super) struct Statements<'a> {
    text: &'a str,
    /// Each statement; `None` when one is not known to only create a macro, since it may
    /// change what the others give.
    found: Option<Vec<Statement>>,
}

/// One `CREATE MACRO` statement.
struct Statement {
    /// The name it creates, lowercase.
    name: String,
    /// It without comments, the layout between two tokens reduced to one space.
    text: String,
    /// The names followed by `(` after the one it creates, lowercase.
    calls: Vec<String>,
}

impl<'a> Statements<'a> {
    /// Reads the statements of the file whose text is `text`.
    pub(super) fn read(text: &'a str) -> Self {
        let found = tokens(text).and_then(|tokens| {
            tokens
                .split(|token| token.is_symbol(';'))
                .filter(|part| part.iter().any(Token::is_significant))
                .map(|part| statement(text, part))
                .collect()
        });
        Self { text, found }
    }

    /// What the hash of the macro `name`, lowercase, is of: its statement, or the whole text of
    /// the file when it is not found with certainty, so that nothing stale is ever kept.
    pub(super) fn hashed(&self, name: &str) -> &str {
        self.only(name).map_or(self.text, |found| &found.text)
    }

    /// Whether the statement of the macro `name` calls `other`, both lowercase, also in the
    /// default value of a parameter, which DuckDB does not give back.
    pub(super) fn calls(&self, name: &str, other: &str) -> bool {
        match self.only(name) {
            Some(found) => found.calls.iter().any(|call| call == other),
            None => name != other && self.text.to_lowercase().contains(other),
        }
    }

    /// The statement of the macro `name`, when it is the only one.
    fn only(&self, name: &str) -> Option<&Statement> {
        let mut found = self.found.iter().flatten().filter(|it| it.name == name);
        found.next().filter(|_| found.next().is_none())
    }
}

/// The statement of `tokens`, which are of `text`; `None` when it is not a `CREATE MACRO`.
fn statement(text: &str, tokens: &[Token]) -> Option<Statement> {
    let written: Vec<&Token> = tokens.iter().filter(|it| it.is_significant()).collect();
    let is_macro = |token: &&Token| token.is_word(text, "macro") || token.is_word(text, "function");
    let (create, rest) = written.split_first()?;
    let keyword = rest.iter().position(is_macro)?;
    let allowed = |token: &&Token| MODIFIERS.iter().any(|word| token.is_word(text, word));
    if !create.is_word(text, "create") || !rest.get(..keyword)?.iter().all(allowed) {
        return None;
    }
    let mut called = rest
        .get(keyword + 1..)?
        .windows(2)
        .filter(|pair| pair[1].is_symbol('('))
        .filter_map(|pair| name(text, pair[0]));
    Some(Statement {
        name: called.next()?,
        text: reduced(text, tokens),
        calls: called.collect(),
    })
}

/// The name `token` writes, lowercase; `None` when it is not a name.
fn name(text: &str, token: &Token) -> Option<String> {
    let written = token.of(text);
    match token.kind {
        TokenKind::Word => Some(written.to_lowercase()),
        TokenKind::Quoted => {
            let inside = written.strip_prefix('"')?.strip_suffix('"')?;
            Some(inside.replace("\"\"", "\"").to_lowercase())
        }
        _ => None,
    }
}

/// `tokens` of `text` without comments, with one space where there was any layout or comment
/// between two of them.
fn reduced(text: &str, tokens: &[Token]) -> String {
    let mut reduced = String::new();
    let mut apart = false;
    for token in tokens {
        if token.is_significant() {
            if apart && !reduced.is_empty() {
                reduced.push(' ');
            }
            reduced.push_str(token.of(text));
            apart = false;
        } else {
            apart = true;
        }
    }
    reduced
}

#[cfg(test)]
mod tests {
    use super::Statements;

    /// What the hash of the macro `m` of the file `text` is of.
    fn hashed(text: &str) -> String {
        Statements::read(text).hashed("m").to_owned()
    }

    #[test]
    fn mg_req_0644_2_a_statement_without_comments_nor_layout() {
        let reduced = "CREATE MACRO m(a := 'x;  --y') AS a";
        for text in [
            "CREATE MACRO m(a := 'x;  --y') AS a;",
            "-- What\nCREATE\n  MACRO m(a := 'x;  --y') /* why; */ AS\ta -- end\n;\n",
            "CREATE MACRO other(b) AS b; CREATE MACRO m(a := 'x;  --y') AS a",
        ] {
            assert_eq!(hashed(text), reduced, "{text}");
        }
        for text in [
            "CREATE MACRO m(a := 'x; --y') AS a",
            "CREATE MACRO m(a := 2) AS a",
            "CREATE MACRO m(b, a) AS a",
            "CREATE MACRO m(a INTEGER) AS a",
        ] {
            assert_eq!(hashed(&format!("{text};")), text);
        }
    }

    #[test]
    fn mg_req_0644_2_the_name_of_each_form() {
        for text in [
            "create or replace temp function M(a) as a",
            "CREATE TEMPORARY MACRO \"M\"(a) AS a",
            "CREATE MACRO IF NOT EXISTS main.m (a) AS a",
        ] {
            assert_eq!(hashed(&format!("{text};\n;")), text);
        }
    }

    #[test]
    fn mg_req_0644_2_a_file_not_read_with_certainty_counts_whole() {
        for text in [
            "CREATE MACRO m(a) AS a; CREATE OR REPLACE MACRO m(a) AS 1;",
            "SET VARIABLE x = 1; CREATE MACRO m(a := getvariable('x')) AS a;",
            "CREATE MACRO other(a) AS a;",
            "CREATE TABLE macro(m INTEGER);",
            "DROP MACRO m(a);",
            "CREATE MACRO m(a) AS 'x;",
        ] {
            assert_eq!(hashed(text), text);
        }
    }

    #[test]
    fn mg_req_0644_1_the_calls_of_a_default_value() {
        let text = "CREATE MACRO one() AS 1; CREATE MACRO \"t\"\"wo\"() AS 2; \
                    CREATE MACRO m(a := One(), b := \"T\"\"wo\" ()) AS three + 'four()';";
        let found = Statements::read(text);
        let of = |name: &str| {
            let every = ["one", "t\"wo", "three", "four", "m"];
            every.map(|other| found.calls(name, other))
        };
        assert_eq!(of("m"), [true, true, false, false, false]);
        assert_eq!(of("one"), [false; 5]);
        // Without certainty, every name the file holds, but not its own.
        let twice = format!("{text} CREATE OR REPLACE MACRO m() AS 3;");
        let found = Statements::read(&twice);
        assert!(found.calls("m", "one") && found.calls("m", "four"));
        assert!(!found.calls("m", "m") && !found.calls("m", "five"));
    }
}
