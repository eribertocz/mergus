//! The number of violations of each test, as an aggregate over the one scan of the table.

use mergus_ports::SqlValue;

use super::{Parameter, quote};
use crate::Test;

/// The aggregates of the tests, with the window columns and joins they need.
pub(super) struct Measures<'a> {
    columns: &'a [String],
    /// The parameters of the aggregates, in order.
    pub(super) parameters: Vec<Parameter>,
    /// The window columns added to the scan, for `unique`.
    pub(super) windows: Vec<String>,
    /// The joins on the distinct keys of referenced models, for `relationship`.
    pub(super) joins: Vec<String>,
}

impl<'a> Measures<'a> {
    pub(super) fn new(columns: &'a [String]) -> Self {
        Self {
            columns,
            parameters: Vec::new(),
            windows: Vec::new(),
            joins: Vec::new(),
        }
    }

    /// The `BIGINT` aggregate counting the violations of `test`, the test number `index`.
    pub(super) fn measure(&mut self, index: usize, test: &Test) -> String {
        match test {
            Test::RowCountChange { max_percent } => self.row_count_change(*max_percent),
            Test::Freshness {
                column,
                max_minutes,
            } => self.freshness(column, *max_minutes),
            _ => {
                let violation = self.violation(index, test);
                format!("count(*) FILTER (WHERE t.__mergus_changed AND ({violation}))")
            }
        }
    }

    /// The condition of a row that violates the row-level `test`.
    fn violation(&mut self, index: usize, test: &Test) -> String {
        match test {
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
            } => self.relationship(index, column, model, model_column),
            Test::Expr { sql } => format!("NOT coalesce(({sql}), false)"),
            Test::RowCountChange { .. } | Test::Freshness { .. } => "false".to_owned(),
        }
    }

    fn values(&mut self, values: impl IntoIterator<Item = SqlValue>) {
        self.parameters
            .extend(values.into_iter().map(Parameter::Value));
    }

    fn not_null(&self, patterns: &[String]) -> String {
        let nulls: Vec<String> = self
            .columns
            .iter()
            .filter(|column| patterns.iter().any(|pattern| matches(pattern, column)))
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
    /// distinct values so that no row is repeated.
    fn relationship(&mut self, index: usize, column: &str, model: &str, target: &str) -> String {
        let alias = format!("__mergus_reference_{}", index + 1);
        let column = column_of(column);
        self.joins.push(format!(
            "LEFT JOIN (SELECT DISTINCT {} AS __mergus_key FROM {}) AS {alias} ON {column} = \
             {alias}.__mergus_key",
            quote(target),
            quote(model)
        ));
        format!("{column} IS NOT NULL AND {alias}.__mergus_key IS NULL")
    }

    /// 1 when the row count of the whole table moved by more than `max_percent` percent
    /// from the previous publication, 0 when it did not or there is none.
    fn row_count_change(&mut self, max_percent: f64) -> String {
        self.parameters.extend([
            Parameter::PreviousRowCount,
            Parameter::PreviousRowCount,
            Parameter::Value(SqlValue::Double(max_percent)),
            Parameter::PreviousRowCount,
        ]);
        "CAST(CASE WHEN CAST(? AS BIGINT) IS NULL THEN 0 WHEN abs(count(*) - CAST(? AS BIGINT)) \
         * 100.0 > CAST(? AS DOUBLE) * CAST(? AS BIGINT) THEN 1 ELSE 0 END AS BIGINT)"
            .to_owned()
    }

    /// 1 when the newest value of the whole table is missing or older than `$run_date`
    /// minus `max_minutes`, 0 otherwise.
    fn freshness(&mut self, column: &str, max_minutes: i64) -> String {
        self.parameters.extend([
            Parameter::RunDate,
            Parameter::Value(SqlValue::Integer(max_minutes)),
        ]);
        let newest = format!("max({})", column_of(column));
        format!(
            "CAST(CASE WHEN {newest} IS NULL OR CAST({newest} AS TIMESTAMP) < CAST(? AS \
             TIMESTAMP) - to_minutes(CAST(? AS BIGINT)) THEN 1 ELSE 0 END AS BIGINT)"
        )
    }
}

/// The column `name` of the scan.
fn column_of(name: &str) -> String {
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
