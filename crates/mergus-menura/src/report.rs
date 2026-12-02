//! The validation report of `menura validate`, and what of it blocks the schema gate
//! (MG-REQ-0232).

use serde_json::Value;

/// The prefix of the warnings the schema gate compares (MG-REQ-0232).
const GATED_WARNINGS: &str = "W0";

/// One error or warning of a validation report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Menura's code, such as `E0B-07` or `W0A-01`.
    pub code: String,
    /// Menura's message.
    pub message: String,
    /// Menura's `location`: `null`, or the document and pointer it names.
    pub location: Value,
}

impl Finding {
    /// Reads one entry of a report's `errors` or `warnings`, as the vendored schema gives it.
    fn read(entry: &Value) -> Self {
        let text = |name: &str| {
            entry
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            code: text("code"),
            message: text("message"),
            location: entry.get("location").cloned().unwrap_or(Value::Null),
        }
    }

    /// Whether `other` has the same code at the same location (MG-REQ-0232).
    fn same(&self, other: &Self) -> bool {
        self.code == other.code && self.location == other.location
    }

    /// The location as `<document><pointer>`, or `no location` when Menura gives none.
    #[must_use]
    pub fn place(&self) -> String {
        let text = |name: &str| self.location.get(name).and_then(Value::as_str);
        match (text("document"), text("pointer")) {
            (Some(document), Some(pointer)) => format!("{document}{pointer}"),
            _ => "no location".to_owned(),
        }
    }
}

/// The errors and warnings of a `menura.validation_report`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValidationReport {
    /// Every error, in Menura's order.
    pub errors: Vec<Finding>,
    /// Every warning, in Menura's order.
    pub warnings: Vec<Finding>,
}

impl ValidationReport {
    /// Reads a document already checked against the vendored schema.
    #[must_use]
    pub fn read(document: &Value) -> Self {
        let list = |name: &str| {
            document
                .get(name)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(Finding::read)
                .collect()
        };
        Self {
            errors: list("errors"),
            warnings: list("warnings"),
        }
    }

    /// What blocks the publication of the candidate schema this report is of (MG-REQ-0232):
    /// every error, then every `W0*` warning that the report of the published schema,
    /// `published`, does not have with the same code and location. With nothing published,
    /// the comparison is against an empty report: every `W0*` warning blocks
    /// (MG-REQ-0232.2).
    #[must_use]
    pub fn blocking(&self, published: Option<&Self>) -> Vec<Finding> {
        let known: &[Finding] = published.map_or(&[], |published| &published.warnings);
        let new_warnings = self.warnings.iter().filter(|warning| {
            warning.code.starts_with(GATED_WARNINGS) && !known.iter().any(|old| old.same(warning))
        });
        self.errors.iter().chain(new_warnings).cloned().collect()
    }
}
