//! The number of violations of each test, as an aggregate over the one scan of the table.

use std::collections::BTreeMap;

use mergus_ports::{SqlText, SqlValue, quote_identifier, quote_qualified, sql};

use super::{CompileError, Parameter};
use crate::{ExprParameter, RunParameter, Test, matches_column};

/// The aggregates of the tests, with the window columns and joins they need.
pub(super) struct Measures<'a> {
    columns: &'a [String],
    references: &'a BTreeMap<String, Vec<String>>,
    /// The parameters of the aggregates, in order.
    pub(super) parameters: Vec<Parameter>,
    /// The window columns added to the scan, for `unique`.
    pub(super) windows: Vec<SqlText>,
    /// The joins on the distinct keys of referenced models, for `relationship`.
    pub(super) joins: Vec<SqlText>,
}

impl<'a> Measures<'a> {
    pub(super) fn new(
        columns: &'a [String],
        references: &'a BTreeMap<String, Vec<String>>,
    ) -> Self {
        Self {
            columns,
            references,
            parameters: Vec::new(),
            windows: Vec::new(),
            joins: Vec::new(),
        }
    }

    /// The `BIGINT` aggregate counting the violations of `test`, the test number `index`.
    pub(super) fn measure(&mut self, index: usize, test: &Test) -> Result<SqlText, CompileError> {
        Ok(match test {
            Test::RowCountChange { max_percent } => self.row_count_change(*max_percent),
            Test::Freshness {
                column,
                max_minutes,
            } => self.freshness(column, *max_minutes),
            _ => {
                let violation = self.violation(index, test)?;
                sql!(
                    "count(*) FILTER (WHERE t.__mergus_changed AND ({violation}))",
                    violation
                )
            }
        })
    }

    /// The condition of a row that violates the row-level `test`.
    pub(super) fn violation(&mut self, index: usize, test: &Test) -> Result<SqlText, CompileError> {
        Ok(match test {
            Test::NotNull { columns } => self.not_null(columns),
            Test::Unique { columns } => self.unique(index, columns),
            Test::AcceptedValues { column, values } => {
                let marks = SqlText::placeholders(values.len());
                self.values(values.iter().cloned());
                let column = column_of(column);
                sql!(
                    "{column} IS NOT NULL AND {column} NOT IN ({marks})",
                    column,
                    marks
                )
            }
            Test::Range { column, min, max } => self.range(column, min.as_ref(), max.as_ref()),
            Test::Relationship {
                column,
                model,
                model_column,
            } => self.relationship(index, column, model, model_column)?,
            Test::Expr { sql, parameters } => self.expr(sql, parameters),
            Test::RowCountChange { .. } | Test::Freshness { .. } => sql!("false"),
        })
    }

    /// A row for which the condition is false or null. Each `$run_date` and `$run_time` of
    /// the text, at the places the parser gave, becomes a bound placeholder (MG-REQ-0812.3).
    fn expr(&mut self, sql: &str, parameters: &[ExprParameter]) -> SqlText {
        let written = |from, to| SqlText::external(sql.get(from..to).unwrap_or_default());
        let mut text = SqlText::default();
        let mut at = 0;
        for parameter in parameters {
            text.push(&written(at, parameter.start));
            let (placeholder, bound) = match parameter.name {
                RunParameter::RunDate => (sql!("CAST(? AS DATE)"), Parameter::RunDate),
                RunParameter::RunTime => (sql!("CAST(? AS TIMESTAMP)"), Parameter::RunTime),
            };
            text.push(&placeholder);
            self.parameters.push(bound);
            at = parameter.end;
        }
        text.push(&written(at, sql.len()));
        crate::expr::negated(&text)
    }

    fn values(&mut self, values: impl IntoIterator<Item = SqlValue>) {
        self.parameters
            .extend(values.into_iter().map(Parameter::Value));
    }

    fn not_null(&self, patterns: &[String]) -> SqlText {
        let nulls: Vec<SqlText> = self
            .columns
            .iter()
            .filter(|column| {
                patterns
                    .iter()
                    .any(|pattern| matches_column(pattern, column))
            })
            .map(|column| sql!("{column} IS NULL", column = column_of(column)))
            .collect();
        if nulls.is_empty() {
            sql!("false")
        } else {
            SqlText::join(nulls, &sql!(" OR "))
        }
    }

    /// A changed row whose key, with no null part, appears more than once in the whole
    /// table (MG-REQ-0814).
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
        let present = columns
            .iter()
            .map(|column| sql!("{column} IS NOT NULL", column = column_of(column)));
        let present = SqlText::join(present, &sql!(" AND "));
        sql!("{present} AND t.{window}", present, window)
    }

    fn range(&mut self, column: &str, min: Option<&SqlValue>, max: Option<&SqlValue>) -> SqlText {
        let column = column_of(column);
        let mut outside = Vec::new();
        if let Some(min) = min {
            outside.push(sql!("{column} < ?", column));
            self.values([min.clone()]);
        }
        if let Some(max) = max {
            outside.push(sql!("{column} > ?", column));
            self.values([max.clone()]);
        }
        SqlText::join(outside, &sql!(" OR "))
    }

    /// A changed row whose value is missing from the whole referenced model, joined on its
    /// distinct values so that no row is repeated (MG-REQ-0814.4).
    fn relationship(
        &mut self,
        index: usize,
        column: &str,
        model: &str,
        target: &str,
    ) -> Result<SqlText, CompileError> {
        let relation =
            self.references
                .get(model)
                .ok_or_else(|| CompileError::MissingReference {
                    model: model.to_owned(),
                })?;
        let alias = quote_identifier(&format!("__mergus_reference_{}", index + 1));
        let column = column_of(column);
        self.joins.push(sql!(
            "LEFT JOIN (SELECT DISTINCT {target} AS __mergus_key FROM {relation}) AS {alias} \
             ON {column} = {alias}.__mergus_key",
            target = quote_identifier(target),
            relation = quote_qualified(relation),
            alias,
            column
        ));
        Ok(sql!(
            "{column} IS NOT NULL AND {alias}.__mergus_key IS NULL",
            column,
            alias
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

    /// 1 when the newest non-null value of the whole table is older than `$run_time` minus
    /// `max_minutes`, or there is none; 0 otherwise. A `DATE` is read as midnight UTC.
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

/// The column `name` of the scan.
pub(super) fn column_of(name: &str) -> SqlText {
    sql!("t.{column}", column = quote_identifier(name))
}
