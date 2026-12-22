//! The parameters a `.sql` model names (MG-REQ-0603, MG-REQ-0694).

use serde_json::{Map, Value};

use super::Position;
use super::known::ParameterPlace;
use super::tree::{Walk, text};
use crate::{ProjectError, ScalarType};

/// The named parameters of `statements`, from DuckDB's `named_param_map`, ordered by the
/// number DuckDB gives each.
pub(super) fn parameters(statements: &[Value]) -> Vec<String> {
    let mut numbered: Vec<(u64, &str)> = statements
        .iter()
        .filter_map(|statement| statement.get("named_param_map").and_then(Value::as_array))
        .flatten()
        .filter_map(|entry| {
            let name = entry.get("key").and_then(Value::as_str)?;
            Some((entry.get("value").and_then(Value::as_u64)?, name))
        })
        .collect();
    numbered.sort_unstable();
    numbered
        .into_iter()
        .map(|(_, name)| name.to_owned())
        .collect()
}

impl Walk<'_> {
    /// Checks a parameter: named, and one the model may use (MG-REQ-0603, MG-REQ-0694.1). The
    /// port binds a `TIMESTAMPTZ` as the `TIMESTAMP` of its UTC instant, so the statement
    /// Mergus sends casts it back.
    pub(super) fn parameter(&mut self, node: &Map<String, Value>, at: Option<usize>) {
        let name = text(node, "identifier");
        let Position { line, column } = self.position(at);
        let start = at.unwrap_or(0);
        let end = node
            .get("query_location_length")
            .and_then(Value::as_u64)
            .and_then(|length| usize::try_from(length).ok())
            .and_then(|length| start.checked_add(length));
        let written = end.and_then(|end| self.text.get(start..end));
        if !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()) {
            let written = written.unwrap_or("?").to_owned();
            let path = self.path.to_owned();
            self.problems.push(ProjectError::PositionalParameter {
                path,
                line,
                column,
                written,
            });
            return;
        }
        let step = self.steps.get(self.current);
        let place = ParameterPlace {
            path: self.path,
            step: step.map_or("", |located| &located.step.name),
            line,
            column,
            mark: "$",
        };
        match self.known.parameter(name, &place) {
            Ok(found) if found.scalar == ScalarType::TimestampTz => {
                if let (Some(end), Some(written)) = (end, written) {
                    let cast = format!("CAST({written} AS {found})");
                    self.rewrites.push((start, end, cast));
                }
            }
            Ok(_) => {}
            Err(problem) => self.problems.push(problem.into()),
        }
    }
}
