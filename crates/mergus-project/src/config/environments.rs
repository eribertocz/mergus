//! The environments of `project.toml` (MG-REQ-1206): `prod`, which always exists, and each
//! `[environments.<name>]`, which overrides the store and the values of the parameters.

use mergus_contracts::{Text, Told, displayed, text};
use std::path::PathBuf;

use serde_json::Value;

use super::Configuration;
use super::warehouse::WAREHOUSE;
use crate::names::closest_within;

/// The environment that always exists, selected when no other is (MG-REQ-1206.2).
pub const PROD: &str = "prod";

/// The table of the environments in `project.toml`.
const ENVIRONMENTS: &str = "environments";

/// The table of `project.toml` that says how `mergus promote` accepts a manifest
/// (MG-REQ-1225).
const PROMOTION: &str = "promotion";

/// The promotion branch when `[promotion]` names none (MG-REQ-1225.1).
pub const DEFAULT_PROMOTION_BRANCH: &str = "main";

/// Whether the environment `name` is a development one, `dev` or a name that starts with
/// `dev-`: its store is its own, and its raw is masked (MG-REQ-1205).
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

    /// The configuration seen from the environment `name`: its `[warehouse]` is the one of the
    /// environment, or that of `prod` when it has none (MG-REQ-1206.2). A parameter has the
    /// environment's value when it gives one (MG-REQ-0693.4). Nothing else changes
    /// (MG-REQ-1206.1, MG-REQ-1206.4).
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
        Ok(Self {
            parameters: self.parameters.for_environment(name),
            own_store: None,
            environment: Some(name.to_owned()),
            ..self.clone()
        })
    }

    /// The `[warehouse]` in use: the one of the environment that sees this configuration, else the
    /// one of the project, which is that of `prod`.
    pub(super) fn warehouse_table(&self) -> Option<&Value> {
        let project = &self.project.value;
        let of = |name: &str| project.get(ENVIRONMENTS)?.get(name)?.get(WAREHOUSE);
        let own = self.environment.as_deref().and_then(of);
        own.or_else(|| of(PROD)).or_else(|| project.get(WAREHOUSE))
    }

    /// The configuration of a development environment, whose store is in `folder` of this
    /// computer, wherever `project.toml` puts that of `prod`; it is encrypted when that one is
    /// (MG-REQ-1205.1).
    #[must_use]
    pub fn with_own_store(mut self, folder: PathBuf) -> Self {
        self.own_store = Some(folder);
        self
    }
}

/// The `catalog` of the store of `prod`, whose kind is that of operations too (MG-REQ-0536.1), in
/// `project`, the `project.toml` of a project as JSON.
#[must_use]
pub fn catalog_of(project: &Value) -> Option<&Value> {
    project
        .get(ENVIRONMENTS)
        .and_then(|environments| environments.get(PROD)?.get(WAREHOUSE))
        .or_else(|| project.get(WAREHOUSE))?
        .get("catalog")
}
