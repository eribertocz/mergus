//! The quoting of identifiers and literals: the only code that writes a name or a constant into
//! an SQL text, one function per dialect and kind (MG-REQ-0152).

use crate::{SqlText, sql};

/// Quotes `identifier` for DuckDB: in double quotes, with each double quote doubled. Every
/// identifier Mergus writes into DuckDB SQL is quoted by this one function (MG-REQ-0007).
#[must_use]
pub fn quote_identifier(identifier: &str) -> SqlText {
    SqlText::external(between('"', identifier))
}

/// Quotes each of `parts` for DuckDB and joins them with `.`: a qualified name, such as
/// `"catalog"."table"`.
#[must_use]
pub fn quote_qualified<T: AsRef<str>>(parts: &[T]) -> SqlText {
    let parts = parts.iter().map(|part| quote_identifier(part.as_ref()));
    SqlText::join(parts, &sql!("."))
}

/// Quotes `text` as a string literal for DuckDB: in single quotes, with each single quote
/// doubled. Only for the statements whose grammar takes no parameter; any other value is bound
/// (MG-REQ-0007).
#[must_use]
pub fn quote_literal(text: &str) -> SqlText {
    SqlText::external(between('\'', text))
}

/// `value` as a keyword/value string of a PostgreSQL connection writes it.
pub(crate) fn quote_keyword_value(value: &str) -> String {
    if value.is_empty() || value.contains([' ', '\'', '\\']) {
        format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
    } else {
        value.to_owned()
    }
}

/// Writes `number` as an integer literal of DuckDB. Only where the grammar takes no parameter;
/// any other value is bound (MG-REQ-0007).
#[must_use]
pub fn quote_integer(number: usize) -> SqlText {
    SqlText::external(number.to_string())
}

/// Quotes `identifier` for PostgreSQL: in double quotes, with each double quote doubled.
#[must_use]
pub fn quote_postgres_identifier(identifier: &str) -> SqlText {
    SqlText::external(between('"', identifier))
}

/// `text` between two `quote`, with each `quote` in it doubled.
fn between(quote: char, text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push(quote);
    for character in text.chars() {
        if character == quote {
            quoted.push(quote);
        }
        quoted.push(character);
    }
    quoted.push(quote);
    quoted
}
