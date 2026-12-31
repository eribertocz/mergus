//! The SQL and the types that a model writes, as statements hold them (MG-REQ-0151.3).

use mergus_ports::SqlText;

use super::lex::tokens;
use crate::pauta::DataType;

/// The query `code` of a model, as its author wrote it, without the `;` after its last token,
/// which does not go inside of another query.
#[must_use]
pub fn model_sql(code: &str) -> SqlText {
    SqlText::external(without_end(code))
}

/// The type of DuckDB that holds `data_type`.
pub(crate) fn type_sql(data_type: &DataType) -> SqlText {
    SqlText::external(data_type.duckdb())
}

/// `text` without the `;` after its last token.
fn without_end(text: &str) -> String {
    let all = tokens(text).unwrap_or_default();
    let last = all
        .iter()
        .rposition(|token| token.is_significant() && !token.is_symbol(';'));
    let kept = all.iter().enumerate();
    let kept =
        kept.filter(|(at, token)| last.is_none_or(|last| *at <= last) || !token.is_symbol(';'));
    kept.map(|(_, token)| token.of(text)).collect()
}

#[cfg(test)]
mod tests {
    use super::model_sql;

    #[test]
    fn mg_req_0630_1_only_the_last_semicolon_goes() {
        for (written, run) in [
            ("SELECT ';' ; -- a;\n", "SELECT ';'  -- a;\n"),
            ("SELECT 1 /* x */", "SELECT 1 /* x */"),
        ] {
            assert_eq!(model_sql(written).as_str(), run);
        }
    }
}
