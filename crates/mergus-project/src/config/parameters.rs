//! The parameters of a project (MG-REQ-0693): `[parameters]` of `project.toml` declares each
//! with a literal that gives it its type and its value, and
//! `[environments.<name>.parameters]` may give it another value.

mod file;
mod literal;

use std::collections::BTreeMap;
use std::fmt;

use mergus_ports::SqlValue;
use serde_json::Value;
use toml::de::DeValue;

use self::literal::{SECRET, holds_secret, parameter};
use crate::closest_name;

pub(super) use self::file::check;

/// The type of one value: of a parameter, or of each item of its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScalarType {
    /// A TOML string.
    Text,
    /// An integer.
    Integer,
    /// A float.
    Float,
    /// A boolean.
    Boolean,
    /// A local date.
    Date,
    /// A local date-time.
    Timestamp,
    /// An offset date-time.
    TimestampTz,
}

/// The type of a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParameterType {
    /// The type of its value, or of each item of its list.
    pub scalar: ScalarType,
    /// Whether it is a list.
    pub list: bool,
}

impl ParameterType {
    /// The type of one value of `scalar`.
    #[must_use]
    pub const fn of(scalar: ScalarType) -> Self {
        let list = false;
        Self { scalar, list }
    }

    /// The type as Python writes it: `str`, `list[datetime.date]`.
    #[must_use]
    pub fn python(self) -> String {
        let scalar = match self.scalar {
            ScalarType::Text => "str",
            ScalarType::Integer => "int",
            ScalarType::Float => "float",
            ScalarType::Boolean => "bool",
            ScalarType::Date => "datetime.date",
            ScalarType::Timestamp | ScalarType::TimestampTz => "datetime.datetime",
        };
        if self.list {
            format!("list[{scalar}]")
        } else {
            scalar.to_owned()
        }
    }
}

impl fmt::Display for ParameterType {
    /// The type as DuckDB writes it: `VARCHAR`, `DATE[]`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.scalar {
            ScalarType::Text => "VARCHAR",
            ScalarType::Integer => "BIGINT",
            ScalarType::Float => "DOUBLE",
            ScalarType::Boolean => "BOOLEAN",
            ScalarType::Date => "DATE",
            ScalarType::Timestamp => "TIMESTAMP",
            ScalarType::TimestampTz => "TIMESTAMPTZ",
        })?;
        formatter.write_str(if self.list { "[]" } else { "" })
    }
}

/// A parameter whose value each run gives (MG-REQ-0603).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunParameter {
    /// Its name.
    pub name: &'static str,
    /// Its type.
    pub data_type: ParameterType,
    /// What its value is.
    pub description: &'static str,
    /// Whether only an incremental model with `partition_by` has it (MG-REQ-0694.1).
    pub of_period: bool,
}

/// The run parameters.
pub const RUN_PARAMETERS: [RunParameter; 4] = [
    RunParameter {
        name: "run_date",
        data_type: ParameterType::of(ScalarType::Date),
        description: "The date of the run's start time in UTC",
        of_period: false,
    },
    RunParameter {
        name: "run_time",
        data_type: ParameterType::of(ScalarType::Timestamp),
        description: "The run's start time in UTC",
        of_period: false,
    },
    RunParameter {
        name: "period_start",
        data_type: ParameterType::of(ScalarType::TimestampTz),
        description: "Start of the period recomputed, incremental models only",
        of_period: true,
    },
    RunParameter {
        name: "period_end",
        data_type: ParameterType::of(ScalarType::TimestampTz),
        description: "End of that period, excluded",
        of_period: true,
    },
];

/// Where the value of a project parameter comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParameterOrigin {
    /// `[parameters]`.
    Project,
    /// `[environments.<name>.parameters]`, the environment being this one.
    Environment(String),
    /// The option `--param` of a command that writes no table (MG-REQ-0697).
    Option,
}

impl fmt::Display for ParameterOrigin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Project => formatter.write_str("project.toml"),
            Self::Environment(name) => write!(formatter, "environment {name}"),
            Self::Option => formatter.write_str("--param"),
        }
    }
}

/// A parameter of the project, with the value a run uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    /// Its type.
    pub data_type: ParameterType,
    /// Its value as JSON, dates and times as their RFC 3339 text (MG-REQ-0696).
    pub json: Value,
    /// Its value as a SQL statement binds it (MG-REQ-0694).
    pub sql: SqlValue,
    /// Where the value comes from.
    pub origin: ParameterOrigin,
}

/// Why the value of `--param` is refused (MG-REQ-0697.1). It never shows the value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParameterValueError {
    /// `[parameters]` declares no such parameter.
    #[error(
        "`--param`: `[parameters]` of `project.toml` declares no `{name}`{}",
        suggestion.as_deref().map_or_else(String::new, |name| format!("; did you mean `{name}`?"))
    )]
    Unknown {
        /// The name given.
        name: String,
        /// The closest declared parameter.
        suggestion: Option<String>,
    },
    /// The value is not a TOML value a parameter may have.
    #[error("`--param`: the value of `{name}`, a `{declared}`, {reason}")]
    Invalid {
        /// The parameter.
        name: String,
        /// Its type.
        declared: String,
        /// Why the value is refused.
        reason: String,
    },
    /// The value has another type.
    #[error("`--param`: `{name}` is a `{declared}`, but the value is a `{given}`")]
    OtherType {
        /// The parameter.
        name: String,
        /// Its type.
        declared: String,
        /// The type of the value.
        given: String,
    },
}

impl ParameterValueError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-0656"
    }
}

/// The parameters of a project, by name, each with the value a run uses: that of
/// `[parameters]`, or of the environment [`crate::Configuration::for_environment`] selects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parameters {
    selected: BTreeMap<String, Parameter>,
    environments: BTreeMap<String, BTreeMap<String, Parameter>>,
}

impl Parameters {
    /// The parameter `name`, when the project declares it.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Parameter> {
        self.selected.get(name)
    }

    /// Every parameter, sorted by name.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Parameter)> {
        self.selected
            .iter()
            .map(|(name, parameter)| (name.as_str(), parameter))
    }

    /// The parameters with the values of the environment `name` where it gives one
    /// (MG-REQ-0693.4).
    #[must_use]
    pub(super) fn for_environment(&self, name: &str) -> Self {
        let mut found = self.clone();
        if let Some(own) = self.environments.get(name) {
            found.selected.extend(own.clone());
        }
        found
    }

    /// The parameters with the value `text`, read as a TOML value, for `name` (MG-REQ-0697.1).
    ///
    /// # Errors
    ///
    /// Fails with [`ParameterValueError`] when no parameter has that name, or the value is not
    /// one of its type.
    pub fn with_value(mut self, name: &str, text: &str) -> Result<Self, ParameterValueError> {
        let Some(declared) = self.selected.get(name).map(|found| found.data_type) else {
            return Err(ParameterValueError::Unknown {
                name: name.to_owned(),
                suggestion: closest(name, &self.selected),
            });
        };
        let invalid = |reason: String| ParameterValueError::Invalid {
            name: name.to_owned(),
            declared: declared.to_string(),
            reason,
        };
        let read = DeValue::parse(text).map_err(|_| {
            let form = "is not a TOML value; a string has quotes, as in `country='\"PE\"'`";
            invalid(form.to_owned())
        })?;
        let origin = ParameterOrigin::Option;
        let parameter = parameter(read.get_ref(), origin).map_err(invalid)?;
        if holds_secret(name, &parameter.json) {
            return Err(invalid(SECRET.to_owned()));
        }
        if parameter.data_type != declared {
            return Err(ParameterValueError::OtherType {
                name: name.to_owned(),
                declared: declared.to_string(),
                given: parameter.data_type.to_string(),
            });
        }
        self.selected.insert(name.to_owned(), parameter);
        Ok(self)
    }
}

/// The parameter of `names` closest to `name` (MG-REQ-0359).
fn closest(name: &str, names: &BTreeMap<String, Parameter>) -> Option<String> {
    closest_name(name, names.keys().map(String::as_str)).map(str::to_owned)
}
