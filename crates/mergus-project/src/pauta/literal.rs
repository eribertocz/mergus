//! The values that a declaration writes, as DuckDB gets them: text that it reads as their type,
//! always in a parameter (MG-REQ-0007).

use mergus_ports::{SqlText, SqlValue, quote_identifier, sql};

use super::DataType;
use super::yaml::{Node, Written};
use crate::sql::type_sql;

/// One written value: an expression of DuckDB, with the values of its parameters in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Literal {
    /// The expression.
    pub sql: SqlText,
    /// The values of its `?`.
    pub values: Vec<SqlValue>,
}

impl Literal {
    /// The expressions of `parts` between commas, each written by `each` with its place, and
    /// the values of all of them.
    pub(crate) fn listed(
        parts: impl IntoIterator<Item = Self>,
        each: impl Fn(usize, SqlText) -> SqlText,
    ) -> Self {
        let mut values = Vec::new();
        let parts = parts.into_iter().enumerate().map(|(at, part)| {
            values.extend(part.values);
            each(at, part.sql)
        });
        let sql = SqlText::join(parts.collect::<Vec<_>>(), &sql!(", "));
        Self { sql, values }
    }
}

impl DataType {
    /// The value `node`, which is one of this type or an empty one.
    pub(crate) fn literal(&self, node: &Node) -> Literal {
        let one = |sql, value: String| Literal {
            sql,
            values: vec![SqlValue::Text(value)],
        };
        let data_type = type_sql(self);
        let (sql, value) = match (self, &node.written) {
            (_, Written::Null) => {
                let sql = sql!("CAST(NULL AS {data_type})", data_type);
                return Literal {
                    sql,
                    values: Vec::new(),
                };
            }
            (Self::Json, _) => (sql!("CAST(? AS JSON)"), node.to_json().to_string()),
            (Self::List(item), _) => {
                let items = node.items().iter().map(|value| item.literal(value));
                let listed = Literal::listed(items, |_, sql| sql);
                let items = listed.sql;
                let sql = sql!("CAST([{items}] AS {data_type})", items, data_type);
                return Literal { sql, ..listed };
            }
            (Self::Map(key, value), _) => return map((key, value), node, &data_type),
            (Self::Struct(fields), _) => {
                let empty = Node {
                    line: node.line,
                    written: Written::Null,
                };
                let values = fields
                    .iter()
                    .map(|(name, field)| field.literal(node.get(name).unwrap_or(&empty)));
                let listed = Literal::listed(values, |at, value| {
                    let name = quote_identifier(&fields[at].0);
                    sql!("{name} := {value}", name, value)
                });
                let packed = listed.sql;
                let sql = sql!(
                    "CAST(struct_pack({packed}) AS {data_type})",
                    packed,
                    data_type
                );
                return Literal { sql, ..listed };
            }
            (Self::Binary, _) => (sql!("unhex(?)"), node.scalar()),
            _ => (sql!("CAST(? AS {data_type})", data_type), node.scalar()),
        };
        one(sql, value)
    }
}

/// The `map` that `node` writes, whose keys and values are of these types.
fn map((key, value): (&DataType, &DataType), node: &Node, data_type: &SqlText) -> Literal {
    let keys = node.entries().iter();
    let keys = keys.map(|entry| key.literal(&key.of_key(&entry.key, entry.line)));
    let keys = Literal::listed(keys, |_, sql| sql);
    let values = node
        .entries()
        .iter()
        .map(|entry| value.literal(&entry.value));
    let values = Literal::listed(values, |_, sql| sql);
    let (names, held) = (keys.sql, values.sql);
    Literal {
        sql: sql!(
            "CAST(map([{names}], [{held}]) AS {data_type})",
            names,
            held,
            data_type
        ),
        values: keys.values.into_iter().chain(values.values).collect(),
    }
}
