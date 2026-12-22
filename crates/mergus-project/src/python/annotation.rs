//! The annotations of the arguments of a step that Mergus checks (MG-REQ-0695.2).

use crate::{ParameterType, ScalarType};

/// What an argument of a step receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Received {
    /// The rows of a step, a model, a raw table or a seed.
    Table,
    /// The value of a parameter of this type.
    Value(ParameterType),
}

impl Received {
    /// Its Python type.
    pub(super) fn python(self) -> String {
        match self {
            Self::Table => LAZY_FRAME.to_owned(),
            Self::Value(of) => of.python(),
        }
    }
}

/// The annotation of an argument that receives rows.
const LAZY_FRAME: &str = "pl.LazyFrame";

/// An annotation Mergus checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Annotation {
    /// `pl.LazyFrame`.
    Table,
    /// One value.
    Value(Name),
    /// A list of values.
    List(Name),
}

/// The Python type of one value. A `datetime` has a time zone or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Name {
    Str,
    Int,
    Float,
    Bool,
    Date,
    Datetime,
}

impl Annotation {
    /// Reads `text`, an annotation as Python writes it back; `None` for one that Mergus does
    /// not check.
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text == LAZY_FRAME {
            return Some(Self::Table);
        }
        let list = ["list[", "typing.List["]
            .iter()
            .find_map(|start| text.strip_prefix(start)?.strip_suffix(']'));
        match list {
            Some(item) => Name::parse(item).map(Self::List),
            None => Name::parse(text).map(Self::Value),
        }
    }

    /// Whether an argument with this annotation accepts what it receives, as Python's typing
    /// rules say: a `float` accepts an `int`, an `int` a `bool` and a `date` a `datetime`, and
    /// a list only one of its own type.
    pub(super) fn fits(self, received: Received) -> bool {
        match (self, received) {
            (Self::Table, Received::Table) => true,
            (Self::Value(name), Received::Value(of)) if !of.list => {
                let of = Name::of(of.scalar);
                name == of
                    || matches!(
                        (name, of),
                        (Name::Float, Name::Int | Name::Bool)
                            | (Name::Int, Name::Bool)
                            | (Name::Date, Name::Datetime)
                    )
            }
            (Self::List(name), Received::Value(of)) => of.list && name == Name::of(of.scalar),
            _ => false,
        }
    }
}

impl Name {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "str" => Self::Str,
            "int" => Self::Int,
            "float" => Self::Float,
            "bool" => Self::Bool,
            "date" | "datetime.date" => Self::Date,
            "datetime" | "datetime.datetime" => Self::Datetime,
            _ => return None,
        })
    }

    fn of(scalar: ScalarType) -> Self {
        match scalar {
            ScalarType::Text => Self::Str,
            ScalarType::Integer => Self::Int,
            ScalarType::Float => Self::Float,
            ScalarType::Boolean => Self::Bool,
            ScalarType::Date => Self::Date,
            ScalarType::Timestamp | ScalarType::TimestampTz => Self::Datetime,
        }
    }
}
