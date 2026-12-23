//! The `typed-sql` check: SQL text is a value of `SqlText` (MG-REQ-0151) and only one module
//! quotes names and literals into it (MG-REQ-0152).
//!
//! The compiler keeps every other text out of a statement, because no `String` converts into
//! `SqlText`. This check holds what the compiler cannot: who calls the doors of the type, the
//! parameters of the `Database` port, and that no code quotes on its own. It reads every Rust
//! file tracked by git outside the directories named `fixtures`, tests included; only the use of
//! `SqlText::external` is free in tests.

use crate::content::lexer::{self, Kind, Token};
use crate::content::{Check, File, Finding};

/// The name of the check.
const NAME: &str = "typed-sql";

/// The check (MG-REQ-0151, MG-REQ-0152).
pub(crate) const TYPED_SQL: Check = Check {
    name: NAME,
    findings,
};

/// The module that defines `SqlText`, whose macro `sql!` alone calls [`HIDDEN`].
const TYPE: &str = "crates/mergus-ports/src/sql_text.rs";

/// The quoting module (MG-REQ-0152).
const QUOTE: &str = "crates/mergus-ports/src/quote.rs";

/// The `Database` port (MG-REQ-0151.2).
const PORT: &str = "crates/mergus-ports/src/database.rs";

/// The functions of `SqlText` that only its macro `sql!` calls, since they take any constant.
const HIDDEN: [&str; 2] = ["constant", "compose"];

/// The files outside tests that call `SqlText::external`, each with the text it wraps
/// (MG-REQ-0151.3).
const EXTERNAL: [(&str, &str); 7] = [
    (
        TYPE,
        "a type DuckDB named, checked against its scalar types",
    ),
    (QUOTE, "the quoted names and literals"),
    (
        "crates/mergus-project/src/reuse/macros.rs",
        "a macro file of the project, for the sandboxed session",
    ),
    (
        "crates/mergus-project/src/sql/step.rs",
        "the SQL of a model, which DuckDB parsed",
    ),
    (
        "crates/mergus-quality/src/query/measure.rs",
        "the condition of an `expr` test, which DuckDB parsed",
    ),
    (
        "crates/mergus-quality/src/syntax/mod.rs",
        "the condition of an `expr` test, for DuckDB to parse",
    ),
    (
        "crates/mergus-source/src/file_types.rs",
        "a type DuckDB named, checked to be one type",
    ),
];

/// The parameters of the port that are text: names it quotes. Any other text is a statement.
const NAMES: [&str; 3] = ["schema", "table", "alias"];

/// The start of the former waiver of `sql-concatenation`, in two parts so that this line does not
/// hold it.
const WAIVER: &str = concat!("// sql:", " identifiers quoted by");

/// A quote doubled inside a string literal, as the source writes it.
const DOUBLED: [&str; 3] = ["\\\"\\\"", "\"\"", "''"];

/// Reports what breaks MG-REQ-0151 or MG-REQ-0152 in `file`.
fn findings(file: &File) -> Vec<Finding> {
    let Some(text) = &file.text else {
        return Vec::new();
    };
    if !file.path.ends_with(".rs") {
        return Vec::new();
    }
    let tokens = lexer::tokens(text);
    let mut found = waivers(text);
    found.extend(doors(&file.path, &tokens));
    if file.path == PORT {
        found.extend(parameters(&tokens));
    }
    if file.path != QUOTE {
        found.extend(quoting(&tokens));
    }
    found
        .into_iter()
        .map(|(line, message)| file.finding(line, NAME, message))
        .collect()
}

/// The former waivers of `text`, which no longer exempt a formatted statement (MG-REQ-0151.3).
fn waivers(text: &str) -> Vec<(usize, String)> {
    (1..)
        .zip(text.lines())
        .filter(|(_, line)| line.trim_start().starts_with(WAIVER))
        .map(|(line, _)| {
            let message = "the waiver of `sql-concatenation` is no longer accepted: build the \
                           statement with `sql!` (MG-REQ-0151.3)";
            (line, message.to_owned())
        })
        .collect()
}

/// The uses of the doors of `SqlText` that `path` may not call, and a file of [`EXTERNAL`] that
/// no longer calls its own.
fn doors(path: &str, tokens: &[Token]) -> Vec<(usize, String)> {
    if path == TYPE {
        return Vec::new();
    }
    let tests = tests_start(path, tokens);
    let listed = EXTERNAL.iter().any(|(file, _)| *file == path);
    let mut used = false;
    let mut found = Vec::new();
    for (index, window) in tokens.windows(4).enumerate() {
        let [first, second, third, last] = window else {
            continue;
        };
        let path_of_type =
            is_word(first, "SqlText") && is_punct(second, ':') && is_punct(third, ':');
        let Kind::Word(function) = &last.kind else {
            continue;
        };
        if !path_of_type {
            continue;
        }
        if HIDDEN.contains(&function.as_str()) {
            found.push((
                last.line,
                format!("only `sql!` calls `SqlText::{function}` (MG-REQ-0151.1)"),
            ));
        } else if function == "external" && index < tests {
            used = true;
            if !listed {
                let message = "`SqlText::external` in a file the check does not list: build the \
                               text with `sql!`, or list the file with what it wraps \
                               (MG-REQ-0151.3)";
                found.push((last.line, message.to_owned()));
            }
        }
    }
    if listed && !used {
        let message = "the check lists this file and it calls no `SqlText::external`: remove it \
                       from the list (MG-REQ-0151.3)";
        found.push((1, message.to_owned()));
    }
    found
}

/// The index of the first token of the tests of the file at `path`: 0 for a file of tests or
/// benchmarks, that of its `#[cfg(test)] mod <name> {` for another, or the end.
fn tests_start(path: &str, tokens: &[Token]) -> usize {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    let in_tests = name == "tests.rs"
        || name.ends_with("_tests.rs")
        || parts.any(|part| matches!(part, "tests" | "benches"));
    if in_tests {
        return 0;
    }
    let start = [
        Kind::Punct('#'),
        Kind::Punct('['),
        Kind::Word("cfg".to_owned()),
        Kind::Punct('('),
        Kind::Word("test".to_owned()),
        Kind::Punct(')'),
        Kind::Punct(']'),
        Kind::Word("mod".to_owned()),
    ];
    tokens
        .windows(start.len() + 2)
        .position(|window| {
            window
                .iter()
                .zip(&start)
                .all(|(token, kind)| token.kind == *kind)
                && window.last().is_some_and(|token| is_punct(token, '{'))
        })
        .unwrap_or(tokens.len())
}

/// The parameters of the port that take a text and are not one of [`NAMES`] (MG-REQ-0151.2).
fn parameters(tokens: &[Token]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let is_text = is_word(token, "str") || is_word(token, "String");
        if !is_text {
            continue;
        }
        // `name: &str`, `name: String` or `name: Option<&str>`.
        let mut before = tokens.get(..index).unwrap_or_default().iter().rev();
        let colon = before.by_ref().find(|token| {
            !is_punct(token, '&') && !is_punct(token, '<') && !is_word(token, "Option")
        });
        let Some(Kind::Word(name)) = before.next().map(|token| &token.kind) else {
            continue;
        };
        if colon.is_some_and(|token| is_punct(token, ':')) && !NAMES.contains(&name.as_str()) {
            found.push((
                token.line,
                format!("`{name}` of the `Database` port is not `SqlText` (MG-REQ-0151.2)"),
            ));
        }
    }
    found
}

/// The code that quotes outside the quoting module (MG-REQ-0152): `replace` with a doubled
/// quote, a `'{}'` format, and a placeholder between quotes in a `sql!` text.
fn quoting(tokens: &[Token]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut sql_text = false;
    for (index, token) in tokens.iter().enumerate() {
        let after = |offset: usize| tokens.get(index + offset);
        if is_word(token, "replace") && after(1).is_some_and(|next| is_punct(next, '(')) {
            // The lexer drops a character literal, so the pattern may be missing.
            let comma = (2..=3).find(|at| after(*at).is_some_and(|next| is_punct(next, ',')));
            let to = comma.and_then(|at| after(at + 1));
            if matches!(to, Some(Token { kind: Kind::Str(to), .. }) if DOUBLED.contains(&to.as_str()))
            {
                let message = "a quote doubled outside the quoting module: call its function \
                               (MG-REQ-0152)";
                found.push((token.line, message.to_owned()));
            }
        }
        let Kind::Str(text) = &token.kind else {
            sql_text = sql_text && is_punct(token, '(')
                || is_word(token, "sql") && after(1).is_some_and(|next| is_punct(next, '!'))
                || sql_text && is_punct(token, '!');
            continue;
        };
        let quoted = if sql_text {
            quoted_placeholder(text)
        } else {
            text.starts_with("'{") && text.ends_with("}'") && text.matches('{').count() == 1
        };
        sql_text = false;
        if quoted {
            let message = "text put between quotes outside the quoting module: call its function \
                           (MG-REQ-0152)";
            found.push((token.line, message.to_owned()));
        }
    }
    found
}

/// Whether `text` holds a `{name}` between two quotes: `'{name}'` or `"{name}"`.
fn quoted_placeholder(text: &str) -> bool {
    text.split('{')
        .skip(1)
        .zip(text.split('{'))
        .any(|(after, before)| {
            let name = after.split('}').next().unwrap_or_default();
            let is_name = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let rest = after.get(name.len() + 1..).unwrap_or_default();
            let between = |quote: &str| before.ends_with(quote) && rest.starts_with(quote);
            is_name && (between("'") || between("\\\"") || between("\""))
        })
}

/// Whether `token` is the word `word`.
fn is_word(token: &Token, word: &str) -> bool {
    matches!(&token.kind, Kind::Word(found) if found == word)
}

/// Whether `token` is the character `character`.
fn is_punct(token: &Token, character: char) -> bool {
    token.kind == Kind::Punct(character)
}

#[cfg(test)]
mod tests {
    use super::{EXTERNAL, PORT, QUOTE, TYPE, TYPED_SQL, findings};
    use crate::content::File;
    use crate::content::tests::repository_findings;

    /// The findings of a file at `path` holding `text`, as `<line>: <message>`.
    fn found(path: &str, text: &str) -> Vec<String> {
        let file = File {
            path: path.to_owned(),
            text: Some(text.to_owned()),
        };
        findings(&file)
            .iter()
            .map(|finding| format!("{}: {}", finding.line, finding.message))
            .collect()
    }

    const OTHER: &str = "crates/mergus-ops/src/other.rs";

    /// Checks that `text` in a file of the library has one finding, on `line`, of `rule`.
    fn refused(text: &str, line: usize, rule: &str) {
        let found = found(OTHER, text);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(found[0].starts_with(&format!("{line}: ")), "{found:?}");
        assert!(found[0].contains(rule), "{found:?}");
    }

    #[test]
    fn mg_req_0151_this_repository_passes() {
        assert_eq!(repository_findings(TYPED_SQL), Vec::<String>::new());
    }

    #[test]
    fn mg_req_0151_only_the_macro_builds_from_constant_text() {
        refused(
            "\nlet a = SqlText::constant(TEXT);",
            2,
            "`SqlText::constant`",
        );
        refused("SqlText::compose(TEXT, &[])", 1, "`SqlText::compose`");
        assert!(found(TYPE, "SqlText::constant(TEXT)").is_empty());
        // Tests too: they show how the code is used.
        let test = "crates/mergus-ops/tests/ops/store.rs";
        assert_eq!(found(test, "SqlText::constant(TEXT)").len(), 1);
        let clean = "let a = SqlText::join(parts, &sql!(\", \")); constant(b); Other::compose(c)";
        assert!(found(OTHER, clean).is_empty());
    }

    #[test]
    fn mg_req_0151_external_text_enters_in_the_listed_files() {
        let text = "fn f() { SqlText::external(text) }";
        refused(text, 1, "MG-REQ-0151.3");
        for (path, _) in EXTERNAL {
            assert!(found(path, text).is_empty(), "{path}");
            let stale = found(path, "fn f() {}");
            assert_eq!(stale.len(), usize::from(path != TYPE), "{path}: {stale:?}");
        }
        for tests in [
            "crates/mergus-ops/tests/ops/store.rs",
            "crates/mergus-ports/src/real/database/tests.rs",
            "crates/mergus-ports/src/real/database/sandbox_tests.rs",
            "crates/mergus-cli/benches/performance.rs",
        ] {
            assert!(found(tests, text).is_empty(), "{tests}");
        }
        let module = "#[cfg(test)]\nmod tests { fn f() { SqlText::external(text) } }";
        assert!(found(OTHER, module).is_empty());
        let declared = "#[cfg(test)]\nmod tests;\nfn f() { SqlText::external(text) }";
        refused(declared, 3, "MG-REQ-0151.3");
    }

    #[test]
    fn mg_req_0151_the_port_takes_no_statement_as_text() {
        for parameter in ["sql: &str", "sql: String", "script: Option<&str>"] {
            let text = format!("fn run(&self,\n{parameter}, count: usize);");
            let found = found(PORT, &text);
            assert_eq!(found.len(), 1, "{parameter}: {found:?}");
            assert!(found[0].starts_with("2: "), "{found:?}");
            assert!(found[0].contains("MG-REQ-0151.2"), "{found:?}");
        }
        let clean = "fn run(&self, sql: &SqlText, schema: Option<&str>, table: &str) -> String; \
                     enum Value { Text(String) }";
        assert!(found(PORT, clean).is_empty());
        assert!(found(OTHER, "fn run(sql: &str);").is_empty());
    }

    #[test]
    fn mg_req_0151_the_waiver_is_refused() {
        let text = concat!(
            "fn f() {\n    // sql:",
            " identifiers quoted by quote_identifier\n}"
        );
        refused(text, 2, "MG-REQ-0151.3");
        assert!(found(OTHER, "// the sql: identifiers quoted by a function").is_empty());
    }

    #[test]
    fn mg_req_0152_quoting_outside_the_module_fails() {
        for text in [
            "name.replace('\"', \"\\\"\\\"\")",
            "name.replace(\"\\\"\", \"\\\"\\\"\")",
            "name.replace('\"', r#\"\"\"\"#)",
            "name.replace('\\'', \"''\")",
            "format!(\"'{text}'\")",
            "format!(\"'{}'\", text)",
            "sql!(\"SELECT '{text}'\", text)",
            "sql!(\n\"SELECT 1 AS \\\"{name}\\\"\", name)",
            "sql!(r#\"SELECT 1 AS \"{name}\"\"#, name)",
        ] {
            let line = if text.contains('\n') { 2 } else { 1 };
            refused(text, line, "MG-REQ-0152");
            assert!(found(QUOTE, &["SqlText::external(a);", text].concat()).is_empty());
        }
    }

    #[test]
    fn mg_req_0152_other_text_passes() {
        for text in [
            "name.replace(\"\\\"\\\"\", \"\\\"\")",
            "name.replace('a', \"\")",
            "replace(a, b)",
            "format!(\"the name '{name}' is taken\")",
            "format!(\"'{a}' and '{b}'\")",
            "sql!(\"SELECT {name}, 'x' FROM {table} WHERE a = 'b'\", name, table)",
            "sql!(\"SELECT {{'a': 1}}\")",
            "other(\"\\\"{name}\\\"\")",
        ] {
            assert_eq!(found(OTHER, text), Vec::<String>::new(), "{text}");
        }
        let toml = File {
            path: "a.toml".to_owned(),
            text: Some("'{a}'".to_owned()),
        };
        assert!(findings(&toml).is_empty());
    }
}
