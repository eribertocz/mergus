//! The files of a new model (MG-REQ-1350.1).

use super::PAUTA_VERSION;
use super::yaml::quoted;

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
    let file = quoted(&[table, ".", extension].concat());
    let code = match is_python {
        true => format!("{{python: {{file: {file}, function: model}}}}"),
        false => format!("{{duckdb: {file}}}"),
    };
    // MG-REQ-0609.2: a step in between is not stored unless somebody asks for it.
    let schema = name.split('.').next().unwrap_or_default();
    let stored = match schema == "intermediate" {
        true => "stored: false\n",
        false => "",
    };
    let name = quoted(name);
    let declaration = format!(
        "pauta: {PAUTA_VERSION}\nname: {name}\ncode: {code}\n{stored}columns:\n  id: {data_type}\n"
    );
    [
        (format!("{folder}/{table}.model.yaml"), declaration),
        (format!("{folder}/{table}.{extension}"), text.to_owned()),
    ]
}

#[cfg(test)]
mod tests {
    use super::quoted;

    /// MG-REQ-1350.1: a name that YAML would read as something else is in quotes.
    #[test]
    fn mg_req_1350_1_a_name_is_quoted_only_when_it_must() {
        for plain in ["gold.sales", "año_1", "sql/a.sql"] {
            assert_eq!(quoted(plain), plain);
        }
        for other in ["2026", "true", "Null"] {
            assert_eq!(quoted(other), format!("\"{other}\""));
        }
        assert_eq!(quoted("the: sales"), "\"the: sales\"");
    }
}
