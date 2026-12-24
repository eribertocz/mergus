//! The names of steps as SQL writes them: quoted only when they must be.

use mergus_ports::quote_identifier;

/// The keywords DuckDB does not accept as a bare name of a table (`duckdb_keywords()`, the
/// categories `reserved` and `type_function`).
#[rustfmt::skip]
const KEYWORDS: [&str; 111] = [
    "all", "analyse", "analyze", "and", "anti", "any", "array", "as", "asc", "asof", "asymmetric",
    "at", "authorization", "binary", "both", "by", "case", "cast", "check", "collate", "collation",
    "column", "columns", "concurrently", "constraint", "create", "cross", "default", "deferrable",
    "desc", "describe", "distinct", "do", "else", "end", "except", "false", "fetch", "for",
    "foreign", "freeze", "from", "full", "generated", "glob", "group", "having", "ilike", "in",
    "initially", "inner", "intersect", "into", "is", "isnull", "join", "lambda", "lateral",
    "leading", "left", "like", "limit", "map", "natural", "not", "notnull", "null", "offset", "on",
    "only", "or", "order", "outer", "overlaps", "pivot", "pivot_longer", "pivot_wider", "placing",
    "positional", "primary", "qualify", "references", "returning", "right", "select", "semi",
    "show", "similar", "some", "struct", "summarize", "symmetric", "table", "tablesample", "then",
    "to", "trailing", "true", "try_cast", "tuple", "union", "unique", "unpack", "unpivot", "using",
    "variadic", "verbose", "when", "where", "window", "with",
];

/// `name` as SQL names a table: bare when it can be, otherwise between double quotes.
pub(crate) fn identifier(name: &str) -> String {
    let mut characters = name.chars();
    let bare = characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
        && !KEYWORDS.contains(&name.to_ascii_lowercase().as_str());
    if bare {
        name.to_owned()
    } else {
        quote_identifier(name).into()
    }
}

/// The name that `written`, a bare or a quoted name, gives.
pub(crate) fn unquoted(written: &str) -> String {
    written
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .map_or_else(|| written.to_owned(), |inside| inside.replace("\"\"", "\""))
}
