//! The files of a new model (MG-REQ-1350.1).

use super::PAUTA_VERSION;

/// The SQL of a new model.
const SQL: &str = "SELECT 1 AS id\n";

/// The Python of a new model: one function returning a one-column Polars lazy frame, as a step
/// must (MG-REQ-0617).
const PYTHON: &str = "import polars as pl\n\n\ndef model() -> pl.LazyFrame:\n    \
                      return pl.LazyFrame({\"id\": [1]})\n";

/// The declaration and the code of a new model `name` in `folder`, each with its path: a query of
/// one row, or the same in Python when `is_python`.
#[must_use]
pub fn new_model_files(folder: &str, name: &str, is_python: bool) -> [(String, String); 2] {
    let table = name.rsplit('.').next().unwrap_or(name);
    let (extension, data_type, text) = match is_python {
        true => ("py", "int64", PYTHON),
        false => ("sql", "int32", SQL),
    };
    let file = yaml(&[table, ".", extension].concat());
    let code = match is_python {
        true => format!("{{python: {{file: {file}, function: model}}}}"),
        false => format!("{{duckdb: {file}}}"),
    };
    let name = yaml(name);
    let declaration = format!(
        "pauta: {PAUTA_VERSION}\nname: {name}\ncode: {code}\ncolumns:\n  id: {data_type}\n"
    );
    [
        (format!("{folder}/{table}.model.yaml"), declaration),
        (format!("{folder}/{table}.{extension}"), text.to_owned()),
    ]
}

/// `text` as YAML writes it: in quotes when a character of it could mean something else.
fn yaml(text: &str) -> String {
    let is_plain = |it: char| it.is_alphanumeric() || matches!(it, '_' | '.');
    let starts = text.starts_with(|first: char| first.is_alphabetic());
    if starts && text.chars().all(is_plain) {
        text.to_owned()
    } else {
        serde_json::Value::from(text).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::yaml;

    /// MG-REQ-1350.1: a name that YAML would read as something else is in quotes.
    #[test]
    fn mg_req_1350_1_a_name_is_quoted_only_when_it_must() {
        for plain in ["gold.sales", "año_1"] {
            assert_eq!(yaml(plain), plain);
        }
        assert_eq!(yaml("2026"), "\"2026\"");
        assert_eq!(yaml("the: sales"), "\"the: sales\"");
    }
}
