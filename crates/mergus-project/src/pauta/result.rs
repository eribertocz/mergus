//! What the code of a model gives: exactly the declared columns (`T204`), each of its type or of
//! one that fits in it without loss (`T205`), with the types of DuckDB
//! (`vendor/pauta/spec/types.md`, MG-REQ-0604.4).

use mergus_contracts::{Text, text};
use mergus_ports::{ResultColumn, SqlText, quote_identifier, sql};

use super::{Column, DUCKDB, DataType, Declaration, Fault, PYTHON, Rule, comparable};
use crate::names::closest_name;
use crate::sql::lex::{Token, tokens};
use crate::sql::{identifier, model_sql, type_sql, unquoted};

/// The simple types and the name DuckDB gives to each.
const NAMES: [(DataType, &str); 16] = [
    (DataType::Boolean, "BOOLEAN"),
    (DataType::Integer(8), "TINYINT"),
    (DataType::Integer(16), "SMALLINT"),
    (DataType::Integer(32), "INTEGER"),
    (DataType::Integer(64), "BIGINT"),
    (DataType::Float(32), "FLOAT"),
    (DataType::Float(64), "DOUBLE"),
    (DataType::String, "VARCHAR"),
    (DataType::Binary, "BLOB"),
    (DataType::Date, "DATE"),
    (DataType::Time, "TIME"),
    (DataType::Timestamp, "TIMESTAMP"),
    (DataType::TimestampTz, "TIMESTAMP WITH TIME ZONE"),
    (DataType::TimestampTz, "TIMESTAMPTZ"),
    (DataType::Uuid, "UUID"),
    (DataType::Json, "JSON"),
];

impl DataType {
    /// The name DuckDB gives to this type.
    #[must_use]
    pub fn duckdb(&self) -> String {
        match self {
            Self::Decimal(digits, scale) => format!("DECIMAL({digits},{scale})"),
            Self::List(item) => format!("{}[]", item.duckdb()),
            Self::Map(key, value) => format!("MAP({}, {})", key.duckdb(), value.duckdb()),
            Self::Struct(fields) => {
                let fields = fields.iter().map(|(name, field)| {
                    let name = quote_identifier(name);
                    format!("{} {}", name.as_str(), field.duckdb())
                });
                format!("STRUCT({})", fields.collect::<Vec<_>>().join(", "))
            }
            simple => {
                let name = NAMES.iter().find(|(data_type, _)| data_type == simple);
                name.map_or("VARCHAR", |(_, name)| *name).to_owned()
            }
        }
    }

    /// The type of the column that DuckDB describes as `name`; `None` for a type without an
    /// equivalent, such as `HUGEINT`.
    #[must_use]
    pub fn of_duckdb(name: &str) -> Option<Self> {
        let all = tokens(name)?;
        let found: Vec<Token> = all.into_iter().filter(Token::is_significant).collect();
        of_tokens(name, &found)
    }

    /// Whether every value of the type of DuckDB `given`, that of a table Mergus did not make,
    /// is held in this one.
    #[must_use]
    pub fn takes(&self, given: &str) -> bool {
        Self::of_table(given).is_some_and(|known| known.fits(self))
    }

    /// The type that holds every value of the type of DuckDB `given`, that of a table Mergus did not
    /// make; `None` when none does.
    #[must_use]
    pub fn of_table(given: &str) -> Option<Self> {
        match given {
            "UTINYINT" => Some(Self::Integer(16)),
            "USMALLINT" => Some(Self::Integer(32)),
            "UINTEGER" => Some(Self::Integer(64)),
            "TIMESTAMP_S" | "TIMESTAMP_MS" => Some(Self::Timestamp),
            enumeration if enumeration.starts_with("ENUM(") => Some(Self::String),
            _ => Self::of_duckdb(given),
        }
    }
}

/// The type that `tokens` of `text` write.
fn of_tokens(text: &str, tokens: &[Token]) -> Option<DataType> {
    if let [item @ .., open, close] = tokens
        && open.is_symbol('[')
        && close.is_symbol(']')
    {
        return Some(DataType::List(Box::new(of_tokens(text, item)?)));
    }
    let (first, last) = (tokens.first()?, tokens.last()?);
    let whole = text.get(first.start..last.end)?;
    if let [name, open, inside @ .., _] = tokens
        && open.is_symbol('(')
    {
        let parts = split(inside);
        return match (name.of(text), parts.as_slice()) {
            ("DECIMAL", [[digits], [scale]]) => Some(DataType::Decimal(
                digits.of(text).parse().ok()?,
                scale.of(text).parse().ok()?,
            )),
            ("MAP", [key, value]) => Some(DataType::Map(
                Box::new(of_tokens(text, key)?),
                Box::new(of_tokens(text, value)?),
            )),
            ("STRUCT", fields) => {
                let field = |field: &&[Token]| {
                    let (name, data_type) = field.split_first()?;
                    Some((unquoted(name.of(text)), of_tokens(text, data_type)?))
                };
                fields
                    .iter()
                    .map(field)
                    .collect::<Option<_>>()
                    .map(DataType::Struct)
            }
            _ => None,
        };
    }
    let mut names = NAMES.iter();
    names
        .find(|(_, name)| *name == whole)
        .map(|(data_type, _)| data_type.clone())
}

/// The parts of `tokens` between the commas that no parenthesis holds.
fn split(tokens: &[Token]) -> Vec<&[Token]> {
    let mut depth = 0_usize;
    tokens
        .split(|token| {
            if token.is_symbol('(') {
                depth += 1;
            } else if token.is_symbol(')') {
                depth = depth.saturating_sub(1);
            }
            depth == 0 && token.is_symbol(',')
        })
        .collect()
}

/// What is wrong in `given`, the columns that the code of `declaration` gives, against the
/// declared ones: their names, then their types. A column that DuckDB cannot tell from another,
/// because only the capitals or the form of their letters differ, is one name twice.
#[must_use]
pub fn check_result(declaration: &Declaration, given: &[ResultColumn]) -> Vec<Fault> {
    let is_named = |column: &&Column, name: &str| comparable(&column.name) == comparable(name);
    let declared: Vec<&Column> = declaration.code_columns().collect();
    let mut faults = Vec::new();
    for (at, column) in given.iter().enumerate() {
        let name = &column.name;
        let before = given.iter().take(at);
        if before
            .into_iter()
            .any(|it| comparable(&it.name) == comparable(name))
        {
            let detail = text!("project-pauta-column-twice", column = name);
            faults.push(of_code(declaration, Rule::T204, detail));
        } else if !declared.iter().any(|it| is_named(it, name)) {
            let closest = closest_name(name, declared.iter().map(|it| it.name.as_str()));
            let detail = text!("project-pauta-column-extra", column = name).suggesting(closest);
            faults.push(of_code(declaration, Rule::T204, detail));
        }
    }
    for column in &declared {
        if !given.iter().any(|it| is_named(column, &it.name)) {
            let detail = text!("project-pauta-column-missing", column = &column.name);
            faults.push(of_code(declaration, Rule::T204, detail));
        }
    }
    if !faults.is_empty() {
        return faults;
    }
    for column in declared {
        let Some(found) = given.iter().find(|it| is_named(&column, &it.name)) else {
            continue;
        };
        let given = DataType::of_duckdb(&found.data_type);
        if !given
            .as_ref()
            .is_some_and(|given| given.fits(&column.data_type))
        {
            let detail = text!(
                "project-pauta-column-type",
                column = &column.name,
                given = given.map_or_else(|| found.data_type.clone(), |it| it.to_string()),
                declared = column.data_type.to_string(),
                name = identifier(&column.name),
                duckdb = column.data_type.duckdb(),
            );
            faults.push(of_code(declaration, Rule::T205, detail));
        }
    }
    faults
}

/// What is wrong in the result of the code of `declaration`, by the file of its code.
fn of_code(declaration: &Declaration, rule: Rule, detail: Text) -> Fault {
    let code = declaration
        .code_of(DUCKDB)
        .or_else(|| declaration.code_of(PYTHON));
    Fault {
        rule,
        path: code
            .map_or(&declaration.path, |code| &code.file.path)
            .clone(),
        line: None,
        column: None,
        detail,
    }
}

/// The query of the declared columns of `declaration`, in its order, with their names and their
/// types, over `code`, which gives them.
#[must_use]
pub fn declared_result(declaration: &Declaration, code: &str) -> SqlText {
    let columns = declaration.code_columns().map(|column| {
        let name = quote_identifier(&column.name);
        let data_type = type_sql(&column.data_type);
        sql!("CAST({name} AS {data_type}) AS {name}", name, data_type)
    });
    let columns = SqlText::join(columns, &sql!(", "));
    let code = model_sql(code);
    sql!("SELECT {columns} FROM (\n{code}\n)", columns, code)
}

#[cfg(test)]
mod tests {
    use super::DataType;

    #[test]
    fn mg_req_0604_4_each_type_of_duckdb_is_the_one_of_pauta() {
        let same = [
            ("BOOLEAN", "boolean"),
            ("BIGINT", "int64"),
            ("DECIMAL(18,2)", "decimal(18,2)"),
            ("TIMESTAMP WITH TIME ZONE", "timestamptz"),
            ("JSON", "json"),
            ("INTEGER[][]", "{list: {list: int32}}"),
            (
                "MAP(VARCHAR, DECIMAL(4,1))",
                "{map: {key: string, value: \"decimal(4,1)\"}}",
            ),
            (
                "STRUCT(\"a b\" INTEGER, \"c\" STRUCT(\"d\" DATE)[])",
                "{struct: {a b: int32, c: {list: {struct: {d: date}}}}}",
            ),
        ];
        for (duckdb, pauta) in same {
            let read = DataType::of_duckdb(duckdb).unwrap();
            assert_eq!(
                (read.duckdb().as_str(), read.to_string().as_str()),
                (duckdb, pauta)
            );
        }
        for other in [
            "HUGEINT",
            "INTERVAL",
            "\"NULL\"",
            "ENUM('a', 'b')",
            "INTEGER[3]",
            "BIT",
            "",
        ] {
            assert_eq!(DataType::of_duckdb(other), None, "{other}");
        }
    }

    #[test]
    fn mg_req_0604_4_a_table_made_outside_gives_some_types_more() {
        for (own, given) in [(16, "UTINYINT"), (32, "USMALLINT"), (64, "UINTEGER")] {
            assert!(DataType::Integer(own).takes(given), "{given}");
            assert!(!DataType::Integer(own / 2).takes(given), "{given}");
        }
        assert!(DataType::String.takes("ENUM('a')"));
        assert!(DataType::Timestamp.takes("TIMESTAMP_MS"));
        assert!(DataType::Integer(64).takes("INTEGER"));
        assert!(!DataType::Date.takes("TIMESTAMP_S"));
    }
}
