//! The parameters that `project.toml` declares and those its environments give (MG-REQ-0693).

use std::collections::BTreeMap;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::literal::parameter;
use super::{Parameter, ParameterOrigin, Parameters, RUN_PARAMETERS, closest};
use crate::config::duration::is_about;
use crate::{ParameterError, ProjectError, is_valid_name, suggest_valid_name};

/// The table of the parameters, in `project.toml` and in an environment.
const PARAMETERS: &str = "parameters";

/// The table of the environments.
const ENVIRONMENTS: &str = "environments";

impl Parameters {
    /// Reads the parameters of `text`, the `project.toml` at `path`, and adds their problems to
    /// `problems` (MG-REQ-0693.1, MG-REQ-0693.2).
    pub(in crate::config) fn read(
        path: &str,
        text: &str,
        problems: &mut Vec<ProjectError>,
    ) -> Self {
        let mut read = Self::default();
        let Ok(root) = DeTable::parse(text) else {
            return read;
        };
        let mut file = File {
            path,
            text,
            problems,
        };
        if let Some(declared) = root.get_ref().get(PARAMETERS) {
            read.selected = file.declared(declared);
        }
        let environments = root.get_ref().get(ENVIRONMENTS);
        let environments = environments.and_then(|value| value.get_ref().as_table());
        for (name, environment) in environments.into_iter().flatten() {
            let own = environment.get_ref().get(PARAMETERS);
            if let Some(own) = own {
                let name = name.get_ref();
                let values = file.of_environment(name, own, &read.selected, &root);
                read.environments.insert(name.to_string(), values);
            }
        }
        read
    }
}

/// Checks the parameters of `text`, the `project.toml` at `path`. The problems its schema found
/// in them give way to the ones of MG-REQ-0693, which name the types.
pub(in crate::config) fn check(path: &str, text: &str, problems: &mut Vec<ProjectError>) {
    let mut found = Vec::new();
    let read = Parameters::read(path, text, &mut found);
    problems.retain(|problem| {
        let of_environment = read
            .environments
            .keys()
            .any(|name| is_about(problem, &table_of(name)));
        !of_environment && !is_about(problem, PARAMETERS)
    });
    problems.append(&mut found);
}

/// The key of the table of the parameters of `environment`.
fn table_of(environment: &str) -> String {
    format!("{ENVIRONMENTS}.{environment}.{PARAMETERS}")
}

/// Why a table that is not one of parameters is refused.
const NO_TABLE: &str = "is not a table of parameters; write `<name> = <value>` in it";

/// The `project.toml` being read.
struct File<'a> {
    path: &'a str,
    text: &'a str,
    problems: &'a mut Vec<ProjectError>,
}

impl File<'_> {
    /// The parameters of `[parameters]`, whose value is `table`: the valid ones.
    fn declared(&mut self, table: &Spanned<DeValue<'_>>) -> BTreeMap<String, Parameter> {
        let mut found = BTreeMap::new();
        let Some(entries) = table.get_ref().as_table() else {
            self.invalid(PARAMETERS, table.span().start, NO_TABLE.to_owned());
            return found;
        };
        for (name, value) in entries {
            let (at, name) = (name.span().start, name.get_ref().as_ref());
            let key = format!("{PARAMETERS}.{name}");
            let read = if RUN_PARAMETERS.iter().any(|run| run.name == name) {
                Err("is the name of a run parameter; choose another name".to_owned())
            } else if is_valid_name(name) {
                parameter(value.get_ref(), ParameterOrigin::Project)
            } else {
                let valid = suggest_valid_name(name);
                Err(format!("is not a lowercase identifier; use `{valid}`"))
            };
            match read {
                Ok(parameter) => {
                    found.insert(name.to_owned(), parameter);
                }
                Err(reason) => self.invalid(&key, at, reason),
            }
        }
        found
    }

    /// The values that `environment` gives in `table` to the parameters `declared` of the file
    /// `root`: the valid ones.
    fn of_environment(
        &mut self,
        environment: &str,
        table: &Spanned<DeValue<'_>>,
        declared: &BTreeMap<String, Parameter>,
        root: &Spanned<DeTable<'_>>,
    ) -> BTreeMap<String, Parameter> {
        let mut found = BTreeMap::new();
        let own = table_of(environment);
        let Some(entries) = table.get_ref().as_table() else {
            self.invalid(&own, table.span().start, NO_TABLE.to_owned());
            return found;
        };
        let written = root.get_ref().get(PARAMETERS);
        for (name, value) in entries {
            let (at, name) = (name.span().start, name.get_ref().as_ref());
            let key = format!("{own}.{name}");
            let origin = ParameterOrigin::Environment(environment.to_owned());
            let given = match parameter(value.get_ref(), origin) {
                Ok(given) => given,
                Err(reason) => {
                    self.invalid(&key, at, reason);
                    continue;
                }
            };
            let place = (environment, key, at);
            match declared.get(name) {
                Some(of) if of.data_type == given.data_type => {
                    found.insert(name.to_owned(), given);
                }
                // Its declaration is the problem, already found.
                None if written.is_some_and(|all| all.get_ref().get(name).is_some()) => {}
                of => self.unfit(name, place, &given, (of, closest(name, declared))),
            }
        }
        found
    }

    /// Reports the value `given` that `environment` gives to `name` in the key `key`, at the byte
    /// `at`: of another type than `declared`, or of no declared parameter, `suggestion` being
    /// the closest.
    fn unfit(
        &mut self,
        name: &str,
        (environment, key, at): (&str, String, usize),
        given: &Parameter,
        (declared, suggestion): (Option<&Parameter>, Option<String>),
    ) {
        let (path, line) = (self.path.to_owned(), self.line(at));
        let (environment, name) = (environment.to_owned(), name.to_owned());
        let given = given.data_type.to_string();
        self.push(match declared {
            Some(declared) => ParameterError::OtherType {
                path,
                line,
                key,
                environment,
                name,
                declared: declared.data_type.to_string(),
                given,
            },
            None => ParameterError::Undeclared {
                path,
                line,
                key,
                environment,
                name,
                given,
                suggestion,
            },
        });
    }

    /// The line of the byte `at`, from 1.
    fn line(&self, at: usize) -> usize {
        let before = self.text.get(..at).unwrap_or_default();
        before.matches('\n').count() + 1
    }

    fn invalid(&mut self, key: &str, at: usize, reason: String) {
        self.push(ParameterError::Invalid {
            path: self.path.to_owned(),
            line: self.line(at),
            key: key.to_owned(),
            reason,
        });
    }

    fn push(&mut self, problem: ParameterError) {
        self.problems.push(problem.into());
    }
}
