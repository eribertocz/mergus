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

    /// Whether an argument with this annotation receives a value of its own type, or an integer
    /// in the place of a float; the items of a list too (MG-REQ-0695.2). Python would accept a
    /// `bool` for an `int` and a `datetime` for a `date`, which Polars computes otherwise.
    pub(super) fn fits(self, received: Received) -> bool {
        let (name, list) = match (self, received) {
            (Self::Table, received) => return received == Received::Table,
            (Self::Value(name), _) => (name, false),
            (Self::List(name), _) => (name, true),
        };
        let Received::Value(of) = received else {
            return false;
        };
        let given = Name::of(of.scalar);
        list == of.list && (name == given || (name, given) == (Name::Float, Name::Int))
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

#[cfg(test)]
mod tests {
    use super::{Annotation, Received};
    use crate::{ParameterType, ScalarType};

    /// The types of a parameter `annotation` fits, among all of them.
    fn fitted(annotation: &str) -> Vec<String> {
        let scalars = [
            ScalarType::Text,
            ScalarType::Integer,
            ScalarType::Float,
            ScalarType::Boolean,
            ScalarType::Date,
            ScalarType::Timestamp,
            ScalarType::TimestampTz,
        ];
        let types = [false, true].into_iter().flat_map(|list| {
            let of = move |scalar| ParameterType { scalar, list };
            scalars.into_iter().map(of)
        });
        let annotation = Annotation::parse(annotation).unwrap();
        assert_eq!(
            annotation.fits(Received::Table),
            annotation == Annotation::Table
        );
        types
            .filter(|of| annotation.fits(Received::Value(*of)))
            .map(|of| of.to_string())
            .collect()
    }

    #[test]
    fn mg_req_0695_2_an_annotation_fits_its_own_type_and_float_an_integer() {
        for (annotation, fits) in [
            ("str", vec!["VARCHAR"]),
            ("int", vec!["BIGINT"]),
            ("float", vec!["BIGINT", "DOUBLE"]),
            ("bool", vec!["BOOLEAN"]),
            ("date", vec!["DATE"]),
            ("datetime.datetime", vec!["TIMESTAMP", "TIMESTAMPTZ"]),
            ("list[int]", vec!["BIGINT[]"]),
            ("typing.List[float]", vec!["BIGINT[]", "DOUBLE[]"]),
            ("list[datetime.date]", vec!["DATE[]"]),
            ("pl.LazyFrame", vec![]),
        ] {
            assert_eq!(fitted(annotation), fits, "{annotation}");
        }
    }
}
