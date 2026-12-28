//! The environments of `project.toml` (MG-REQ-1206): `prod`, which always exists, and each
//! `[environments.<name>]`, which overrides the gold zone and the values of the parameters.

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use serde_json::{Value, json};

use super::Configuration;
use crate::names::closest_within;

/// The environment that always exists, selected when no other is (MG-REQ-1206.2).
pub const PROD: &str = "prod";

/// The table of the environments in `project.toml`.
const ENVIRONMENTS: &str = "environments";

/// The key of the gold zone, in `project.toml` and in an environment's table.
const GOLD: &str = "gold";

/// The zones a `dev-*` environment has of its own (MG-REQ-1205.1).
const OWN_ZONES: [&str; 2] = ["raw", "ops"];

/// The keys of a zone that do not say where it is stored: a `dev-*` environment keeps what
/// `project.toml` declares for them.
const NOT_STORAGE: [&str; 3] = ["detail_days", "summary_months", "failing_rows_sample"];

/// The table of `project.toml` that says how `mergus promote` accepts a manifest
/// (MG-REQ-1225).
const PROMOTION: &str = "promotion";

/// The promotion branch when `[promotion]` names none (MG-REQ-1225.1).
pub const DEFAULT_PROMOTION_BRANCH: &str = "main";

/// Whether the environment `name` is a development one, `dev` or a name that starts with
/// `dev-`: its raw and its registry of loads are its own, and masked (MG-REQ-1205).
#[must_use]
pub fn is_dev(name: &str) -> bool {
    name == "dev" || name.starts_with("dev-")
}

/// An environment that `project.toml` does not declare (MG-REQ-1206.3).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct UndeclaredEnvironment {
    /// The name given.
    pub name: String,
    /// The declared name closest to it.
    pub closest: String,
}

impl Told for UndeclaredEnvironment {
    fn text(&self) -> Text {
        text!(
            "project-undeclared-environment",
            name = &self.name,
            closest = &self.closest
        )
    }
}

displayed!(UndeclaredEnvironment);

impl Configuration {
    /// The branch a commit promoted to `prod` must be reachable from: `branch` of
    /// `[promotion]`, else [`DEFAULT_PROMOTION_BRANCH`] (MG-REQ-1225.1).
    #[must_use]
    pub fn promotion_branch(&self) -> &str {
        self.project
            .value
            .get(PROMOTION)
            .and_then(|promotion| promotion.get("branch"))
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_PROMOTION_BRANCH)
    }

    /// The names of the environments: `prod` and every declared one, sorted (MG-REQ-1206.2).
    #[must_use]
    pub fn environments(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .project
            .value
            .get(ENVIRONMENTS)
            .and_then(Value::as_object)
            .map(|declared| declared.keys().cloned().collect())
            .unwrap_or_default();
        if !names.iter().any(|name| name == PROD) {
            names.push(PROD.to_owned());
        }
        names.sort();
        names
    }

    /// The configuration seen from the environment `name`: its `[gold]` is the environment's
    /// own gold, or, for `prod` without one, `[gold]` (MG-REQ-1206.2). Another environment
    /// without a gold has none. A parameter has the environment's value when it gives one
    /// (MG-REQ-0693.4). Nothing else changes (MG-REQ-1206.1, MG-REQ-1206.4).
    ///
    /// # Errors
    ///
    /// Fails with [`UndeclaredEnvironment`], naming the closest declared name, when `name`
    /// is neither `prod` nor declared (MG-REQ-1206.3).
    pub fn for_environment(&self, name: &str) -> Result<Self, UndeclaredEnvironment> {
        let names = self.environments();
        if !names.iter().any(|declared| declared == name) {
            let closest = closest_within(name, names.iter().map(String::as_str), usize::MAX)
                .unwrap_or(PROD)
                .to_owned();
            return Err(UndeclaredEnvironment {
                name: name.to_owned(),
                closest,
            });
        }
        let own = self
            .project
            .value
            .get(ENVIRONMENTS)
            .and_then(|declared| declared.get(name))
            .and_then(|environment| environment.get(GOLD))
            .cloned();
        let mut selected = self.clone();
        selected.parameters = self.parameters.for_environment(name);
        if let Value::Object(project) = &mut selected.project.value {
            match own {
                Some(gold) => {
                    project.insert(GOLD.to_owned(), gold);
                }
                None if name != PROD => {
                    project.remove(GOLD);
                }
                None => {}
            }
        }
        Ok(selected)
    }

    /// The configuration with the raw and ops zones local, in `raw/` and `ops/` of
    /// `directory`, wherever `project.toml` stores them; `None` leaves it without either
    /// (MG-REQ-1205.1). Its `ops/` holds the registry of loads, never `ops.duckdb`.
    #[must_use]
    pub fn with_own_raw(mut self, directory: Option<&Path>) -> Self {
        if let Value::Object(project) = &mut self.project.value {
            for zone in OWN_ZONES {
                match directory {
                    Some(directory) => {
                        let location = directory.join(zone).display().to_string();
                        let mut own = json!({ "profile": "local", "location": location });
                        for key in NOT_STORAGE {
                            if let Some(value) = project.get(zone).and_then(|zone| zone.get(key)) {
                                own[key] = value.clone();
                            }
                        }
                        project.insert(zone.to_owned(), own);
                    }
                    None => {
                        project.remove(zone);
                    }
                }
            }
        }
        self
    }
}
