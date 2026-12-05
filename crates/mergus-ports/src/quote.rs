//! The quoting of DuckDB identifiers.

/// Quotes `identifier` for DuckDB: in double quotes, with each double quote doubled. Every
/// identifier Mergus writes into DuckDB SQL is quoted by this one function (MG-REQ-0007).
#[must_use]
pub fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}
