//! What an environment other than `prod` reuses of the current `prod` manifest, decided once for
//! a run, a plan, a preview and the check after a save (MG-REQ-1203).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_plan::{Plan, PlanRequest};
use mergus_project::{PROD, is_dev};

use super::{
    MixedRun, ProdProject, ReuseError, ReusePorts, check_shared_writes, masked_models, mixed_run,
    prod_manifest, read_reused, reused_definitions, shares_prod_gold,
};
use crate::compute::WorkContext;
use crate::{CyclePorts, ProjectView, Stop};

/// What an environment other than `prod` reuses: the current `prod` manifest, and the project as
/// `prod` sees it (MG-REQ-1203).
#[derive(Clone, Debug)]
pub struct Reuse<'v> {
    prod: MergusManifest,
    project: ProdProject<'v>,
    /// The definition hash of each model it may reuse, by name.
    definitions: BTreeMap<String, String>,
}

/// What `view` reuses from `prod` (MG-REQ-1203.1): every definition `prod` has, less, in a
/// `dev-*` environment, those of the models whose raw is masked there, which it computes from
/// its own raw (MG-REQ-1203.6). `None` for `prod`, or when `prod` has never published.
///
/// # Errors
///
/// Stops with `MG-1203` when the manifest cannot be read.
pub fn reused<'v>(
    ports: &CyclePorts<'_>,
    view: &'v ProjectView,
) -> Result<Option<Reuse<'v>>, Stop> {
    if ports.env == PROD {
        return Ok(None);
    }
    let read = &view.read;
    let Some(prod) = prod_manifest(ports.files, &read.root, &view.every)? else {
        return Ok(None);
    };
    let mut definitions = reused_definitions(&read.layout, &prod);
    if is_dev(ports.env) {
        let models = read.models.iter();
        let models = models.map(|model| (model.options.name.as_str(), model.inputs.as_slice()));
        let own = masked_models(&models.collect::<Vec<_>>(), &view.every.sources);
        definitions.retain(|model, _| !own.contains(model));
    }
    Ok(Some(Reuse {
        prod,
        project: ProdProject {
            root: &read.root,
            configuration: &view.every,
            layout: &read.layout,
        },
        definitions,
    }))
}

impl Reuse<'_> {
    /// The current `prod` manifest.
    #[must_use]
    pub fn prod(&self) -> &MergusManifest {
        &self.prod
    }

    /// What the publication of a run in `environment` starts from: the current `prod` manifest,
    /// and whether the gold is `prod`'s (MG-REQ-1209).
    pub(crate) fn start(&self, environment: &str) -> (&MergusManifest, bool) {
        let shares_prod = shares_prod_gold(self.project.configuration, environment);
        (&self.prod, shares_prod)
    }

    /// Gives `request` the definition hash of each model it may reuse.
    pub(crate) fn give(&self, request: &mut PlanRequest) {
        request.reuse.clone_from(&self.definitions);
    }

    /// Stops with `MG-1202` when `plan` would write a table of the `prod` manifest
    /// (MG-REQ-1202.2). A `dev-*` environment with a gold of its own computes a model `prod`
    /// has with the same definition (MG-REQ-1203.6), into its own gold: no table of `prod`.
    pub(crate) fn not_shared(&self, environment: &str, plan: &Plan) -> Result<(), Stop> {
        if is_dev(environment) && !shares_prod_gold(self.project.configuration, environment) {
            return Ok(());
        }
        Ok(check_shared_writes(self.project.layout, plan, &self.prod)?)
    }

    /// What the run of `plan` in `environment` both reuses and computes, for which it publishes
    /// nothing (MG-REQ-1203.5); `None` for a run that publishes, as every one into the gold of
    /// `prod` (MG-REQ-1209).
    #[must_use]
    pub fn withheld(&self, environment: &str, plan: &Plan) -> Option<MixedRun> {
        if shares_prod_gold(self.project.configuration, environment) {
            return None;
        }
        mixed_run(plan)
    }

    /// The pinned result of each reused model of `plan` that a computed step reads, or that is
    /// in `tested`, those the tests of the run name, written into the run's `scratch` directory
    /// (MG-REQ-1203.2, MG-REQ-0803.4).
    pub(crate) fn pinned(
        &self,
        context: &WorkContext<'_>,
        (plan, tested): (&Plan, &BTreeSet<String>),
        scratch: &Path,
    ) -> Result<BTreeMap<String, PathBuf>, Stop> {
        let ports = ReusePorts {
            files: context.ports.files,
            database: context.database,
            clock: Arc::clone(&context.ports.adapter_clock),
        };
        Ok(read_reused(
            &ports,
            self.project,
            plan,
            (&self.prod, tested),
            scratch,
        )?)
    }
}

impl From<ReuseError> for Stop {
    fn from(error: ReuseError) -> Self {
        Diagnostic::of_code(error.code(), error.to_string()).into()
    }
}
