//! INV-07 asserted at runtime (MG-REQ-0146): a column that looks personal and has no `[pii]`
//! decision is never written to raw. Each batch is checked just before it is written; a
//! violation stops the table before the write, and is reported as an internal error
//! (`architecture/invariants.md`). The run then stops without publishing.

use arrow::datatypes::Schema;
use mergus_contracts::{Text, Told, displayed, text};

/// The invariant this module asserts, as its errors name it.
const INV_07: &str = "INV-07";

/// A batch about to be written to raw holds a column the PII detector held, or has not
/// decided on yet: INV-07 does not hold (MG-REQ-0146).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct UnclassifiedPii {
    /// The source.
    pub source_name: String,
    /// The declared table.
    pub table: String,
    /// The column.
    pub column: String,
}

impl UnclassifiedPii {
    /// The `MG-####` code of the error, that of an internal error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-1304"
    }
}

impl Told for UnclassifiedPii {
    fn text(&self) -> Text {
        text!(
            "load-unclassified-pii",
            invariant = INV_07,
            source_name = &self.source_name,
            table = &self.table,
            column = &self.column
        )
    }
}

displayed!(UnclassifiedPii);

/// Checks that `schema`, of a batch about to be written to raw for `table` of `source_name`,
/// has none of the columns `unclassified`.
///
/// # Errors
///
/// Fails with [`UnclassifiedPii`], naming the first such column of `schema`.
pub(crate) fn check_classified(
    (source_name, table): (&str, &str),
    unclassified: &[String],
    schema: &Schema,
) -> Result<(), UnclassifiedPii> {
    match schema
        .fields()
        .iter()
        .find(|field| unclassified.contains(field.name()))
    {
        Some(field) => Err(UnclassifiedPii {
            source_name: source_name.to_owned(),
            table: table.to_owned(),
            column: field.name().clone(),
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use arrow::datatypes::{DataType, Field, Schema};

    use super::check_classified;

    fn schema(names: &[&str]) -> Schema {
        Schema::new(
            names
                .iter()
                .map(|name| Field::new(*name, DataType::Utf8, true))
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn mg_req_0146_unclassified_column_is_not_written() {
        let held = vec!["email".to_owned(), "phone".to_owned()];
        let error =
            check_classified(("erp", "customers"), &held, &schema(&["id", "phone"])).unwrap_err();
        assert_eq!(error.code(), "MG-1304");
        assert_eq!(error.column, "phone");
        let message = error.to_string();
        assert!(
            message.starts_with("internal error: INV-07 does not hold"),
            "{message}"
        );
        assert!(
            message.contains("table erp.customers: column phone"),
            "{message}"
        );
        assert!(check_classified(("erp", "customers"), &held, &schema(&["id", "name"])).is_ok());
    }
}
