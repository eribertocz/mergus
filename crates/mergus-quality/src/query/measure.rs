//! The number of bad rows of each check, as an aggregate over the one scan of the table.

use mergus_ports::{SqlText, SqlValue, quote_identifier, quote_qualified, sql};
use mergus_project::{Literal, RESULT, model_sql};

use super::{CompileError, Parameter, Relation};
use crate::Test;

/// The aggregates of the checks, with the window columns and joins they need.
pub(super) struct Measures<'a> {
    relation: &'a Relation<'a>,
    /// The parameters of the aggregates, in order.
    pub(super) parameters: Vec<Parameter>,
    /// The window columns added to the scan, for `key`.
    pub(super) windows: Vec<SqlText>,
    /// The joins on the distinct values of other tables, for `reference`.
    pub(super) joins: Vec<SqlText>,
}

impl<'a> Measures<'a> {
    pub(super) fn new(relation: &'a Relation<'a>) -> Self {
        Self {
            relation,
            parameters: Vec::new(),
            windows: Vec::new(),
            joins: Vec::new(),
        }
    }

    /// The `BIGINT` aggregate counting the bad rows of `test`, the check number `index`.
    pub(super) fn measure(&mut self, index: usize, test: &Test) -> Result<SqlText, CompileError> {
        Ok(match test {
            Test::RowCountChange { max_percent } => self.row_count_change(*max_percent),
            Test::OneRow => sql!("CAST(count(*) <> 1 AS BIGINT)"),
            Test::Rows { min, max } => {
                let out = self.out_of(&sql!("count(*)"), min.as_ref(), max.as_ref());
                sql!("CAST(({out}) AS BIGINT)", out)
            }
            Test::Query { sql, .. } => self.query(sql),
            Test::Freshness {
                column,
                max_minutes,
            } => self.freshness(column, *max_minutes),
            _ => {
                let violation = self.violation(index, test)?;
                sql!("count(*) FILTER (WHERE {violation})", violation)
            }
        })
    }

    /// The condition of a bad row of the row-level `test`; of any other check, no row.
    pub(super) fn violation(&mut self, index: usize, test: &Test) -> Result<SqlText, CompileError> {
        Ok(match test {
            Test::Required { column } => sql!("{column} IS NULL", column = column_of(column)),
            Test::Unique { columns } => self.unique(index, columns),
            Test::Allowed { column, values } => {
                let values: Vec<SqlText> = values.iter().map(|it| self.literal(it)).collect();
                let values = SqlText::join(values, &sql!(", "));
                sql!(
                    "{column} NOT IN ({values})",
                    column = column_of(column),
                    values
                )
            }
            Test::Range { column, min, max } => {
                self.out_of(&column_of(column), min.as_ref(), max.as_ref())
            }
            Test::Reference {
                columns,
                table,
                target,
            } => self.reference(index, columns, (table, target))?,
            _ => sql!("false"),
        })
    }

    /// The expression of `literal`, whose values are the next parameters.
    fn literal(&mut self, literal: &Literal) -> SqlText {
        let values = literal.values.iter().cloned();
        self.parameters.extend(values.map(Parameter::Value));
        literal.sql.clone()
    }

    /// The condition of a `value` less than `min` or greater than `max`. It is neither for an
    /// empty one.
    fn out_of(&mut self, value: &SqlText, min: Option<&Literal>, max: Option<&Literal>) -> SqlText {
        let min = min.map(|min| {
            let edge = self.literal(min);
            sql!("{value} < {edge}", value, edge)
        });
        let max = max.map(|max| {
            let edge = self.literal(max);
            sql!("{value} > {edge}", value, edge)
        });
        SqlText::join(min.into_iter().chain(max), &sql!(" OR "))
    }

    /// The number of rows that the query `code` of a person returns. It reads the table by itself,
    /// by the only name it knows.
    fn query(&self, code: &str) -> SqlText {
        sql!(
            "(SELECT count(*) FROM (WITH {result} AS (SELECT * FROM {table}) \
             SELECT * FROM (\n{code}\n)))",
            result = quote_identifier(RESULT),
            table = quote_qualified(self.relation.name),
            code = model_sql(code)
        )
    }

    /// A row whose key, with no empty part, appears more than once.
    fn unique(&mut self, index: usize, columns: &[String]) -> SqlText {
        let window = quote_identifier(&format!("__mergus_unique_{}", index + 1));
        let keys = columns.iter().map(|column| quote_identifier(column));
        // A row has a duplicate when its partition holds a row before or after it. `lag` and
        // `lead` keep the window on the one scan, where DuckDB rewrites a windowed `count(*)`
        // into a second scan joined back.
        let keys = SqlText::join(keys, &sql!(", "));
        self.windows.push(sql!(
            "lag(true) OVER (PARTITION BY {keys} ORDER BY {keys}) IS NOT NULL OR lead(true) \
             OVER (PARTITION BY {keys} ORDER BY {keys}) IS NOT NULL AS {window}",
            keys,
            window
        ));
        let present = present(columns);
        sql!("{present} AND t.{window}", present, window)
    }

    /// A row whose values, with none empty, no row of the other table has. The join is on its
    /// distinct values, so that no row is repeated.
    fn reference(
        &mut self,
        index: usize,
        columns: &[String],
        (table, target): (&str, &[String]),
    ) -> Result<SqlText, CompileError> {
        let relation = self.relation.references.get(table);
        let relation = relation.ok_or_else(|| CompileError::MissingReference {
            table: table.to_owned(),
        })?;
        let alias = quote_identifier(&format!("__mergus_reference_{}", index + 1));
        let key = |at: usize| quote_identifier(&format!("__mergus_key_{}", at + 1));
        let keys = target.iter().enumerate().map(|(at, column)| {
            let (column, key) = (quote_identifier(column), key(at));
            sql!("{column} AS {key}", column, key)
        });
        let pairs = columns.iter().enumerate().map(|(at, column)| {
            let (column, key) = (column_of(column), key(at));
            sql!("{column} = {alias}.{key}", column, alias, key)
        });
        self.joins.push(sql!(
            "LEFT JOIN (SELECT DISTINCT {keys} FROM {relation}) AS {alias} ON {pairs}",
            keys = SqlText::join(keys, &sql!(", ")),
            relation = quote_qualified(relation),
            alias,
            pairs = SqlText::join(pairs, &sql!(" AND "))
        ));
        let (present, key) = (present(columns), key(0));
        Ok(sql!(
            "{present} AND {alias}.{key} IS NULL",
            present,
            alias,
            key
        ))
    }

    /// 1 when the row count `n` of the whole table and the published count `p` give
    /// `|n - p| * 100 > max * p`, 0 when they do not or `p` is null (MG-REQ-0812.2).
    fn row_count_change(&mut self, max_percent: f64) -> SqlText {
        self.parameters.extend([
            Parameter::PublishedRowCount,
            Parameter::PublishedRowCount,
            Parameter::Value(SqlValue::Double(max_percent)),
            Parameter::PublishedRowCount,
        ]);
        sql!(
            "CAST(CASE WHEN CAST(? AS BIGINT) IS NULL THEN 0 WHEN abs(count(*) - CAST(? AS BIGINT)) \
         * 100.0 > CAST(? AS DOUBLE) * CAST(? AS BIGINT) THEN 1 ELSE 0 END AS BIGINT)"
        )
    }

    /// 1 when the newest value of the column is older than the run's start minus `max_minutes`, or
    /// there is none; 0 otherwise. A `DATE` is read as midnight UTC.
    fn freshness(&mut self, column: &str, max_minutes: i64) -> SqlText {
        self.parameters.extend([
            Parameter::RunTime,
            Parameter::Value(SqlValue::Integer(max_minutes)),
        ]);
        let newest = sql!(
            "max(CAST({column} AS TIMESTAMP))",
            column = column_of(column)
        );
        sql!(
            "CAST(CASE WHEN {newest} IS NULL OR {newest} < CAST(? AS TIMESTAMP) - \
             to_minutes(CAST(? AS BIGINT)) THEN 1 ELSE 0 END AS BIGINT)",
            newest
        )
    }
}

/// That no column of `columns` is empty.
fn present(columns: &[String]) -> SqlText {
    let present = columns
        .iter()
        .map(|column| sql!("{column} IS NOT NULL", column = column_of(column)));
    SqlText::join(present, &sql!(" AND "))
}

/// The column `name` of the scan.
pub(super) fn column_of(name: &str) -> SqlText {
    sql!("t.{column}", column = quote_identifier(name))
}
