//! The documents Menura prints, checked against the vendored schemas (MG-REQ-0299.5,
//! MG-REQ-0299.6).

use mergus_contracts::names::{
    MENURA_INTEGRITY_CHECKS, MENURA_MIGRATION_REPORT, MENURA_VALIDATION_REPORT,
};
use mergus_contracts::{Text, text};
use mergus_ports::ProcessOutput;
use serde_json::{Value, json};

use crate::MenuraError;

/// The schema of the migration report of the pinned release.
const MIGRATION_REPORT: &str =
    include_str!("../../../vendor/menura/1.7.0/migration-report.schema.json");

/// The schema of the validation report and the compile error of the pinned release.
const COMPILE_ERROR: &str = include_str!("../../../vendor/menura/1.7.0/compile-error.schema.json");

/// The schema of the integrity checks of the pinned release.
const INTEGRITY_CHECKS: &str =
    include_str!("../../../vendor/menura/1.7.0/integrity-checks.schema.json");

/// A document a Menura command prints on success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Document {
    /// `menura.migration_report`, printed by `migrate`.
    MigrationReport,
    /// `menura.validation_report`, printed by `validate`.
    ValidationReport,
    /// `menura.integrity_checks`, printed by `integrity-checks`.
    IntegrityChecks,
}

impl Document {
    /// Returns the contract name the document carries.
    #[must_use]
    pub fn contract(self) -> &'static str {
        match self {
            Self::MigrationReport => MENURA_MIGRATION_REPORT,
            Self::ValidationReport => MENURA_VALIDATION_REPORT,
            Self::IntegrityChecks => MENURA_INTEGRITY_CHECKS,
        }
    }

    /// Returns the text of its vendored schema.
    fn schema(self) -> &'static str {
        match self {
            Self::MigrationReport => MIGRATION_REPORT,
            Self::ValidationReport => COMPILE_ERROR,
            Self::IntegrityChecks => INTEGRITY_CHECKS,
        }
    }
}

/// Reads the document `expected` from the output of the Menura command `command`, such as
/// `migrate`.
///
/// Standard output is read for status 0 and 1. It must be valid against the vendored schema of
/// `expected` and carry its contract; status 1 is accepted only for a validation report, whose
/// errors are a result, not a failure.
///
/// # Errors
///
/// Fails with [`MenuraError::Compile`] when the command printed a compile error (its messages), and
/// with [`MenuraError::Command`] when it exited with another status (its standard error), or printed no valid `expected` document.
pub fn read_output(
    expected: Document,
    command: &str,
    output: &ProcessOutput,
) -> Result<Value, MenuraError> {
    let failed = |message: Text| MenuraError::Command {
        command: command.to_owned(),
        message,
    };
    match output.code {
        Some(0 | 1) => {}
        _ => return Err(failed(stderr(output))),
    }
    let document: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| failed(text!("menura-not-json", error)))?;
    let accepted = output.code == Some(0) || expected == Document::ValidationReport;
    if accepted && carries(&document, expected.contract()) {
        check(expected.schema(), &document).map_err(failed)?;
        return Ok(document);
    }
    if output.code == Some(1) && check(COMPILE_ERROR, &document).is_ok() {
        return Err(MenuraError::Compile {
            command: command.to_owned(),
            message: messages(&document),
        });
    }
    Err(failed(text!(
        "menura-no-document",
        contract = expected.contract()
    )))
}

/// Whether `document` carries the contract `name`.
fn carries(document: &Value, name: &str) -> bool {
    document.get("contract").and_then(Value::as_str) == Some(name)
}

/// Makes `schema`, and every schema in it, accept an object with a member it does not know: a
/// newer release of Menura may add one (MG-REQ-0222). What it says of the known members stays.
fn accept_newer(schema: &mut Value) {
    match schema {
        Value::Object(members) => {
            members.remove("additionalProperties");
            // A constant object refuses every other member: each of its own is a constant instead.
            if let Some(Value::Object(constant)) = members.get("const").cloned() {
                members.remove("const");
                let names: Vec<&String> = constant.keys().collect();
                members.insert("required".to_owned(), json!(names));
                let each = constant.iter();
                let each = each.map(|(name, value)| (name.clone(), json!({ "const": value })));
                members.insert("properties".to_owned(), Value::Object(each.collect()));
            }
            members.values_mut().for_each(accept_newer);
        }
        Value::Array(items) => items.iter_mut().for_each(accept_newer),
        _ => {}
    }
}

/// Validates `document` against `schema`, which accepts the members it does not know
/// (MG-REQ-0222), giving the first violation.
fn check(schema: &str, document: &Value) -> Result<(), Text> {
    let mut schema: Value =
        serde_json::from_str(schema).map_err(|error| text!("menura-schema-not-json", error))?;
    accept_newer(&mut schema);
    let validator = jsonschema::draft202012::new(&schema)
        .map_err(|error| text!("menura-schema-not-valid", error = error.to_string()))?;
    match validator.iter_errors(document).next() {
        None => Ok(()),
        Some(error) => Err(text!(
            "menura-not-of-schema",
            at = error.instance_path().to_string(),
            error = error.to_string()
        )),
    }
}

/// The `message` of every entry of a compile error's `errors`, joined by `; `.
fn messages(document: &Value) -> Text {
    let messages = document
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get("message").and_then(Value::as_str))
        .collect::<Vec<_>>();
    Text::verbatim(messages.join("; "))
}

/// The standard error of the command, trimmed.
fn stderr(output: &ProcessOutput) -> Text {
    let text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    match output.code {
        Some(code) if text.is_empty() => text!("menura-exited", code),
        None if text.is_empty() => text!("menura-signalled"),
        _ => Text::verbatim(text),
    }
}

#[cfg(test)]
mod tests {
    use mergus_ports::ProcessOutput;

    use super::stderr;

    #[test]
    fn mg_req_0299_5_a_command_that_says_nothing_is_told_by_how_it_ended() {
        let said = |code: Option<i32>, text: &str| {
            let output = ProcessOutput {
                code,
                stdout: Vec::new(),
                stderr: text.as_bytes().to_vec(),
            };
            stderr(&output).to_string()
        };
        assert_eq!(said(Some(3), " \n"), "it exited with status 3");
        assert_eq!(said(None, ""), "a signal ended it");
        assert_eq!(said(Some(3), " no model\n"), "no model");
        assert_eq!(said(None, "no model"), "no model");
    }
}
