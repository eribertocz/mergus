//! What a declaration asks for that this tool cannot give.

use mergus_contracts::{Text, text};
use mergus_ports::ResultColumn;

use super::fault::{Fault, Rule};
use super::{Column, DUCKDB, DataType, Declaration, PYTHON, accepted_columns, comparable};

impl Declaration {
    /// What this declaration asks for that no version of Mergus gives: an extension (`T211`), or
    /// code for another engine (`T201`).
    #[must_use]
    pub fn unknown(&self) -> Vec<Fault> {
        let mut faults = Vec::new();
        for extension in &self.requires {
            let detail = text!("project-pauta-extension", extension);
            faults.push(self.fault(Rule::T211, "requires", detail));
        }
        let runs = |engine: &str| self.code_of(engine).is_some();
        if !self.external && !runs(DUCKDB) && !runs(PYTHON) {
            faults.push(self.fault(Rule::T201, "code", text!("project-pauta-no-engine")));
        }
        for check in self.checks.iter().filter(|check| !check.code.is_empty()) {
            if !check.code.iter().any(|code| code.engine == DUCKDB) {
                faults.push(Fault {
                    line: Some(check.line),
                    ..self.fault(Rule::T201, "checks", text!("project-pauta-no-engine"))
                });
            }
        }
        faults
    }

    /// What this declaration asks for that Mergus reads and does not run yet, `T214`.
    #[must_use]
    pub fn unsupported(&self) -> Vec<Fault> {
        let python = self
            .code_of(PYTHON)
            .filter(|_| self.code_of(DUCKDB).is_none());
        let asked = [
            ("parts", self.parts.is_some()),
            ("history", self.history.is_some()),
            ("code", python.is_some_and(|code| !code.includes.is_empty())),
        ];
        let asked = asked.into_iter().filter(|(_, asks)| *asks);
        asked
            .map(|(field, _)| {
                let shown = match field {
                    "code" => "includes",
                    field => field,
                };
                self.fault(
                    Rule::T214,
                    field,
                    text!("project-pauta-not-yet", field = shown),
                )
            })
            .collect()
    }

    /// That the external table of this declaration is not there, `T217`.
    #[must_use]
    pub fn missing(&self) -> Fault {
        let detail = text!("project-pauta-external-none", table = &self.name);
        self.fault(Rule::T217, "name", detail)
    }

    /// What is wrong in `given`, the columns of the external table of this declaration: one that
    /// is not there, or is there twice, `T204`, and one whose values do not fit in the declared
    /// type, `T205`. The table may have more, and a name that Pauta does not take is the one that
    /// its declaration has (MG-REQ-0609.7).
    #[must_use]
    pub fn check_external(&self, given: &[ResultColumn]) -> Vec<Fault> {
        let mut faults = Vec::new();
        let accepted = accepted_columns(given.iter().map(|it| it.name.as_str()));
        let given: Vec<ResultColumn> = given
            .iter()
            .zip(accepted)
            .map(|(it, name)| ResultColumn {
                name,
                data_type: it.data_type.clone(),
            })
            .collect();
        for column in &self.columns {
            let same = |it: &&ResultColumn| comparable(&it.name) == comparable(&column.name);
            let mut found = given.iter().filter(same);
            let wrong = match (found.next(), found.next()) {
                (None, _) => {
                    let known = given.iter().map(|it| it.name.as_str());
                    let near = crate::closest_name(&column.name, known);
                    let detail = text!(
                        "project-pauta-external-missing",
                        table = &self.name,
                        column = &column.name
                    );
                    Some((Rule::T204, detail.suggesting(near)))
                }
                (Some(_), Some(_)) => {
                    let detail = text!(
                        "project-pauta-external-twice",
                        table = &self.name,
                        column = &column.name
                    );
                    Some((Rule::T204, detail))
                }
                (Some(found), None) => {
                    let fits = column.data_type.takes(&found.data_type);
                    (!fits).then(|| (Rule::T205, self.other_type(column, &found.data_type)))
                }
            };
            faults.extend(wrong.map(|(rule, detail)| Fault {
                rule,
                path: self.path.clone(),
                line: Some(column.line),
                column: None,
                detail,
            }));
        }
        faults
    }

    /// That `column` is of the type `given` in the table.
    fn other_type(&self, column: &Column, given: &str) -> Text {
        text!(
            "project-pauta-external-type",
            table = &self.name,
            column = &column.name,
            given =
                DataType::of_duckdb(given).map_or_else(|| given.to_owned(), |it| it.to_string()),
            declared = column.data_type.to_string()
        )
    }

    /// That this declaration breaks `rule` in `field`.
    fn fault(&self, rule: Rule, field: &str, detail: Text) -> Fault {
        Fault {
            rule,
            path: self.path.clone(),
            line: Some(self.line_of(&[field])),
            column: None,
            detail,
        }
    }
}
