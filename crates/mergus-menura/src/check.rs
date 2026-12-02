//! The checks of `integrity_checks` and the values their parameters are bound to
//! (MG-REQ-0234.1).

use mergus_ports::SqlValue;
use serde_json::Value;

use crate::{IntegrityChecks, MenuraError};

/// The time zone Mergus binds to every `time_zone` parameter (MG-REQ-0234.1).
pub const BOUND_TIME_ZONE: &str = "UTC";

/// The command whose document the checks are read from.
const COMMAND: &str = "integrity-checks";

/// What a check verifies, as its `kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckKind {
    /// `key_uniqueness`.
    KeyUniqueness,
    /// `orphan_keys`.
    OrphanKeys,
    /// `temporal_orphans`.
    TemporalOrphans,
    /// `summary`: the check of a summary, which carries its `build`.
    Summary,
    /// `population`.
    Population,
    /// `semi_additive`.
    SemiAdditive,
}

impl CheckKind {
    fn read(name: &str) -> Option<Self> {
        Some(match name {
            "key_uniqueness" => Self::KeyUniqueness,
            "orphan_keys" => Self::OrphanKeys,
            "temporal_orphans" => Self::TemporalOrphans,
            "summary" => Self::Summary,
            "population" => Self::Population,
            "semi_additive" => Self::SemiAdditive,
            _ => return None,
        })
    }

    /// The name of the kind, as `integrity_checks` and `catalog_state` spell it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::KeyUniqueness => "key_uniqueness",
            Self::OrphanKeys => "orphan_keys",
            Self::TemporalOrphans => "temporal_orphans",
            Self::Summary => "summary",
            Self::Population => "population",
            Self::SemiAdditive => "semi_additive",
        }
    }
}

/// A value Mergus binds to a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// `time_zone`: [`BOUND_TIME_ZONE`].
    TimeZone,
    /// `period_from`: the first period of a summary's range.
    PeriodFrom,
    /// `period_to`: the last period of a summary's range.
    PeriodTo,
}

/// What a parameter is bound to.
#[derive(Clone, Debug, PartialEq)]
pub enum Argument {
    /// A fixed `value`, bound unchanged.
    Value(Value),
    /// A `binding` Mergus fills.
    Binding(Binding),
}

/// One parameter of a query.
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    /// Its position, from 1.
    pub position: u32,
    /// What it is bound to.
    pub argument: Argument,
}

/// The query that builds a summary, read but not run before phase 0.6 (MG-REQ-0237.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    /// The query.
    pub sql: String,
    /// Its parameters.
    pub parameters: Vec<Parameter>,
    /// The columns of the summary, in order.
    pub columns: Vec<String>,
}

/// One check of `integrity_checks`.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// Its identifier.
    pub check_id: String,
    /// What it verifies.
    pub kind: CheckKind,
    /// The relation it verifies.
    pub target: String,
    /// The hash of its definition.
    pub definition_hash: String,
    /// The query, which returns the rows that violate it.
    pub sql: String,
    /// The parameters of the query.
    pub parameters: Vec<Parameter>,
    /// The relations the query reads.
    pub sources: Vec<String>,
    /// The query that builds the summary, for a check of kind `summary` only.
    pub build: Option<Build>,
}

impl Check {
    /// Whether it is the check of a summary, which carries the summary's `build`.
    #[must_use]
    pub fn is_summary(&self) -> bool {
        self.kind == CheckKind::Summary
    }
}

/// Why the parameters of a query cannot be bound.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BindError {
    /// The positions are not 1 to the number of parameters, each once.
    #[error("the positions of its parameters are not 1 to {count}, each once")]
    Positions {
        /// The number of parameters.
        count: usize,
    },
    /// A parameter is bound to `period_from` or `period_to`, which only the queries of a
    /// summary have, and Mergus builds no summary yet (MG-REQ-0237.3).
    #[error("the parameter at position {position} is bound to a period, which only a summary has")]
    Period {
        /// Its position.
        position: u32,
    },
    /// A fixed value is a JSON array or object.
    #[error("the value of the parameter at position {position} is not a scalar")]
    NotScalar {
        /// Its position.
        position: u32,
    },
}

/// Binds `parameters` by position (MG-REQ-0234.1): a `value` unchanged and `time_zone` to
/// [`BOUND_TIME_ZONE`].
///
/// # Errors
///
/// Fails with a [`BindError`] when the positions are not 1 to the number of parameters, when
/// a value is not a scalar, or when a parameter is bound to a period (MG-REQ-0237.3).
pub fn bind(parameters: &[Parameter]) -> Result<Vec<SqlValue>, BindError> {
    let mut ordered: Vec<&Parameter> = parameters.iter().collect();
    ordered.sort_by_key(|parameter| parameter.position);
    let contiguous = ordered
        .iter()
        .zip(1..)
        .all(|(parameter, expected)| parameter.position == expected);
    if !contiguous {
        return Err(BindError::Positions {
            count: parameters.len(),
        });
    }
    ordered
        .into_iter()
        .map(|parameter| match &parameter.argument {
            Argument::Value(value) => scalar(value).ok_or(BindError::NotScalar {
                position: parameter.position,
            }),
            Argument::Binding(Binding::TimeZone) => Ok(SqlValue::Text(BOUND_TIME_ZONE.to_owned())),
            Argument::Binding(Binding::PeriodFrom | Binding::PeriodTo) => Err(BindError::Period {
                position: parameter.position,
            }),
        })
        .collect()
}

/// A JSON scalar as the SQL value it is, unchanged.
fn scalar(value: &Value) -> Option<SqlValue> {
    match value {
        Value::Null => Some(SqlValue::Null),
        Value::Bool(value) => Some(SqlValue::Boolean(*value)),
        Value::Number(number) => number
            .as_i64()
            .map(SqlValue::Integer)
            .or_else(|| number.as_f64().map(SqlValue::Double)),
        Value::String(text) => Some(SqlValue::Text(text.clone())),
        Value::Array(_) | Value::Object(_) => None,
    }
}

impl IntegrityChecks {
    /// The checks of the document, in its order.
    ///
    /// # Errors
    ///
    /// Fails with [`MenuraError::Command`] when a check lacks a field the vendored schema
    /// requires.
    pub fn checks(&self) -> Result<Vec<Check>, MenuraError> {
        self.document
            .get("checks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(read_check)
            .collect::<Option<Vec<Check>>>()
            .ok_or_else(|| MenuraError::Command {
                command: COMMAND.to_owned(),
                message: "a check of its document lacks a field of the vendored schema".to_owned(),
            })
    }
}

fn text(entry: &Value, name: &str) -> Option<String> {
    entry.get(name).and_then(Value::as_str).map(str::to_owned)
}

fn texts(entry: &Value, name: &str) -> Option<Vec<String>> {
    entry
        .get(name)?
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn read_check(entry: &Value) -> Option<Check> {
    let build = match entry.get("build") {
        None => None,
        Some(build) => Some(Build {
            sql: text(build, "sql")?,
            parameters: read_parameters(build)?,
            columns: texts(build, "columns")?,
        }),
    };
    Some(Check {
        check_id: text(entry, "check_id")?,
        kind: CheckKind::read(entry.get("kind")?.as_str()?)?,
        target: text(entry, "target")?,
        definition_hash: text(entry, "definition_hash")?,
        sql: text(entry, "sql")?,
        parameters: read_parameters(entry)?,
        sources: texts(entry, "sources")?,
        build,
    })
}

fn read_parameters(entry: &Value) -> Option<Vec<Parameter>> {
    entry
        .get("parameters")?
        .as_array()?
        .iter()
        .map(|parameter| {
            let position = u32::try_from(parameter.get("position")?.as_u64()?).ok()?;
            let argument = match (parameter.get("value"), parameter.get("binding")) {
                (Some(value), None) => Argument::Value(value.clone()),
                (None, Some(binding)) => Argument::Binding(match binding.as_str()? {
                    "time_zone" => Binding::TimeZone,
                    "period_from" => Binding::PeriodFrom,
                    "period_to" => Binding::PeriodTo,
                    _ => return None,
                }),
                _ => return None,
            };
            Some(Parameter { position, argument })
        })
        .collect()
}
