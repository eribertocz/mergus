//! The number of violations of each test, as an aggregate over the one scan of the table.

use std::collections::BTreeMap;

use mergus_ports::SqlValue;

use super::{CompileError, Parameter, qualified, quote};
use crate::{ExprParameter, RunParameter, Test};

/// The aggregates of the tests, with the window columns and joins they need.
pub(super) struct Measures<'a> {
    columns: &'a [String],
    references: &'a BTreeMap<String, Vec<String>>,
    /// The parameters of the aggregates, in order.
    pub(super) parameters: Vec<Parameter>,
    /// The window columns added to the scan, for `unique`.
    pub(super) windows: Vec<String>,
    /// The joins on the distinct keys of referenced models, for `relationship`.
    pub(super) joins: Vec<String>,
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
    pub(super) fn measure(&mut self, index: usize, test: &Test) -> Result<String, CompileError> {
        Ok(match test {
            Test::RowCountChange { max_percent } => self.row_count_change(*max_percent),
            Test::Freshness {
                column,
                max_minutes,
            } => self.freshness(column, *max_minutes),
            _ => {
                let violation = self.violation(index, test)?;
                format!("count(*) FILTER (WHERE t.__mergus_changed AND ({violation}))")
            }
        })
    }

    /// The condition of a row that violates the row-level `test`.
    pub(super) fn violation(&mut self, index: usize, test: &Test) -> Result<String, CompileError> {
        Ok(match test {
            Test::NotNull { columns } => self.not_null(columns),
            Test::Unique { columns } => self.unique(index, columns),
            Test::AcceptedValues { column, values } => {
                let marks: Vec<&str> = values.iter().map(|_| "?").collect();
                self.values(values.iter().cloned());
                let column = column_of(column);
                format!(
                    "{column} IS NOT NULL AND {column} NOT IN ({})",
                    marks.join(", ")
                )
            }
            Test::Range { column, min, max } => self.range(column, min.as_ref(), max.as_ref()),
            Test::Relationship {
                column,
                model,
                model_column,
            } => self.relationship(index, column, model, model_column)?,
            Test::Expr { sql, parameters } => self.expr(sql, parameters),
            Test::RowCountChange { .. } | Test::Freshness { .. } => "false".to_owned(),
        })
    }

    /// A row for which the condition is false or null. Each `$run_date` and `$run_time` of
    /// the text, at the places the parser gave, becomes a bound placeholder (MG-REQ-0812.3).
    fn expr(&mut self, sql: &str, parameters: &[ExprParameter]) -> String {
        let mut text = String::new();
        let mut at = 0;
        for parameter in parameters {
            text.push_str(sql.get(at..parameter.start).unwrap_or_default());
            let (placeholder, bound) = match parameter.name {
                RunParameter::RunDate => ("CAST(? AS DATE)", Parameter::RunDate),
                RunParameter::RunTime => ("CAST(? AS TIMESTAMP)", Parameter::RunTime),
            };
            text.push_str(placeholder);
            self.parameters.push(bound);
            at = parameter.end;
        }
        text.push_str(sql.get(at..).unwrap_or_default());
        crate::expr::negated(&text)
    }

    fn values(&mut self, values: impl IntoIterator<Item = SqlValue>) {
        self.parameters
            .extend(values.into_iter().map(Parameter::Value));
    }

    fn not_null(&self, patterns: &[String]) -> String {
        let nulls: Vec<String> = self
            .columns
            .iter()
            .filter(|column| {
                let column = column.to_ascii_lowercase();
                patterns
                    .iter()
                    .any(|pattern| matches(&pattern.to_ascii_lowercase(), &column))
            })
            .map(|column| format!("{} IS NULL", column_of(column)))
            .collect();
        if nulls.is_empty() {
            "false".to_owned()
        } else {
            nulls.join(" OR ")
        }
    }

    /// A changed row whose key, with no null part, appears more than once in the whole
    /// table (MG-REQ-0814).
    fn unique(&mut self, index: usize, columns: &[String]) -> String {
        let window = format!("__mergus_unique_{}", index + 1);
        let keys: Vec<String> = columns.iter().map(|column| quote(column)).collect();
        // A row has a duplicate when its partition holds a row before or after it. `lag` and
        // `lead` keep the window on the one scan, where DuckDB rewrites a windowed `count(*)`
        // into a second scan joined back.
        let keys = keys.join(", ");
        self.windows.push(format!(
            "lag(true) OVER (PARTITION BY {keys} ORDER BY {keys}) IS NOT NULL OR lead(true) \
             OVER (PARTITION BY {keys} ORDER BY {keys}) IS NOT NULL AS {window}"
        ));
        let present: Vec<String> = columns
            .iter()
            .map(|column| format!("{} IS NOT NULL", column_of(column)))
            .collect();
        format!("{} AND t.{window}", present.join(" AND "))
    }

    fn range(&mut self, column: &str, min: Option<&SqlValue>, max: Option<&SqlValue>) -> String {
        let column = column_of(column);
        let mut outside = Vec::new();
        if let Some(min) = min {
            outside.push(format!("{column} < ?"));
            self.values([min.clone()]);
        }
        if let Some(max) = max {
            outside.push(format!("{column} > ?"));
            self.values([max.clone()]);
        }
        outside.join(" OR ")
    }

    /// A changed row whose value is missing from the whole referenced model, joined on its
    /// distinct values so that no row is repeated (MG-REQ-0814.4).
    fn relationship(
        &mut self,
        index: usize,
        column: &str,
        model: &str,
        target: &str,
    ) -> Result<String, CompileError> {
        let relation =
            self.references
                .get(model)
                .ok_or_else(|| CompileError::MissingReference {
                    model: model.to_owned(),
                })?;
        let alias = format!("__mergus_reference_{}", index + 1);
        let column = column_of(column);
        self.joins.push(format!(
            "LEFT JOIN (SELECT DISTINCT {} AS __mergus_key FROM {}) AS {alias} ON {column} = \
             {alias}.__mergus_key",
            quote(target),
            qualified(relation)
        ));
        Ok(format!(
            "{column} IS NOT NULL AND {alias}.__mergus_key IS NULL"
        ))
    }

    /// 1 when the row count `n` of the whole table and the published count `p` give
    /// `|n - p| * 100 > max * p`, 0 when they do not or `p` is null (MG-REQ-0812.2).
    fn row_count_change(&mut self, max_percent: f64) -> String {
        self.parameters.extend([
            Parameter::PublishedRowCount,
            Parameter::PublishedRowCount,
            Parameter::Value(SqlValue::Double(max_percent)),
            Parameter::PublishedRowCount,
        ]);
        "CAST(CASE WHEN CAST(? AS BIGINT) IS NULL THEN 0 WHEN abs(count(*) - CAST(? AS BIGINT)) \
         * 100.0 > CAST(? AS DOUBLE) * CAST(? AS BIGINT) THEN 1 ELSE 0 END AS BIGINT)"
            .to_owned()
    }

    /// 1 when the newest non-null value of the whole table is older than `$run_time` minus
    /// `max_minutes`, or there is none; 0 otherwise. A `DATE` is read as midnight UTC.
    fn freshness(&mut self, column: &str, max_minutes: i64) -> String {
        self.parameters.extend([
            Parameter::RunTime,
            Parameter::Value(SqlValue::Integer(max_minutes)),
        ]);
        let newest = format!("max(CAST({} AS TIMESTAMP))", column_of(column));
        format!(
            "CAST(CASE WHEN {newest} IS NULL OR {newest} < CAST(? AS TIMESTAMP) - \
             to_minutes(CAST(? AS BIGINT)) THEN 1 ELSE 0 END AS BIGINT)"
        )
    }
}

/// The column `name` of the scan.
pub(super) fn column_of(name: &str) -> String {
    let mut column = String::from("t.");
    column.push_str(&quote(name));
    column
}

/// Whether `name` matches `pattern`, whose `*` matches any text.
fn matches(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return false;
    };
    if parts.len() == 1 {
        return pattern == name;
    }
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    for middle in &parts[1..parts.len() - 1] {
        match rest.find(middle) {
            Some(at) => rest = &rest[at + middle.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}
