//! DuckDB type names, as `DESCRIBE` writes them: whether they lose information from DuckDB to
//! Polars (MG-REQ-0634.2), by the one table of types (MG-REQ-0604).

use mergus_ports::types::{Carried, carried, members};

/// The types a run carries as another one that keep the rule of MG-REQ-0634.2: a value of more
/// than 38 digits does not cross.
const LOSSY: [&str; 2] = ["HUGEINT", "UHUGEINT"];

/// Whether `data_type` loses information from DuckDB to Polars (MG-REQ-0634.2): `HUGEINT`,
/// `UHUGEINT`, `UNION`, `BIT`, `INTERVAL`, a `DECIMAL` of more than 38 digits, a type the
/// table does not know, or a list, struct or map holding one of these.
pub(crate) fn lossy(data_type: &str) -> bool {
    let text = data_type.trim();
    match carried(text) {
        Carried::Same(_) => false,
        Carried::As(_) => LOSSY.contains(&text),
        Carried::Refused if text.starts_with("UNION(") && text.ends_with(')') => true,
        Carried::Refused => members(text).is_none_or(|inner| inner.into_iter().any(lossy)),
    }
}
