//! What a run in an environment other than `prod` reuses from `prod` (MG-REQ-1203).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::RealClock;
use mergus_project::{Configuration, PROD, Source, is_dev};
use mergus_runtime::{
    Adopted, ProdProject, ReadProject, ReusePorts, Run, check_shared_writes, masked_models,
    prod_manifest, read_reused, reused_definitions, shares_prod_gold,
};

use super::of_run;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::run::Ports;
use crate::work::Context;

/// What an environment other than `prod` reuses: the current `prod` manifest, and the
/// project as `prod` sees it (MG-REQ-1203).
pub(super) struct Reuse<'a> {
    prod: &'a MergusManifest,
    project: ProdProject<'a>,
}

impl<'a> Reuse<'a> {
    /// What `read` reuses from `prod`, whose gold `original`, the configuration of every
    /// environment, gives.
    pub(super) fn new(
        prod: &'a MergusManifest,
        read: &'a ReadProject,
        original: &'a Configuration,
    ) -> Self {
        Self {
            prod,
            project: ProdProject {
                root: &read.root,
                configuration: original,
                layout: &read.layout,
            },
        }
    }

    /// The `MG-1202` diagnostic when `plan` would write a table of the `prod` manifest
    /// (MG-REQ-1202.2). A `dev-*` environment with a gold of its own computes a model `prod`
    /// has with the same definition (MG-REQ-1203.6), into its own gold: no table of `prod`.
    pub(super) fn shared_write(&self, environment: &str, plan: &Plan) -> Option<Diagnostic> {
        if is_dev(environment) && !shares_prod_gold(self.project.configuration, environment) {
            return None;
        }
        check_shared_writes(self.project.layout, plan, self.prod)
            .err()
            .map(|error| Diagnostic::of_code(error.code(), error.to_string()))
    }

    /// The pinned result of each reused model of `plan` that a computed step reads, written
    /// into the run's `scratch` directory (MG-REQ-1203.2), or the `MG-1203` diagnostic.
    pub(super) fn pinned(
        &self,
        context: &Context<'_>,
        plan: &Plan,
        scratch: &Path,
    ) -> Result<BTreeMap<String, PathBuf>, Box<Diagnostic>> {
        let ports = ReusePorts {
            files: context.ports.files,
            database: context.database,
            // The DuckLake adapter reads its clock only to expire snapshots, which a pinned
            // read never does.
            clock: Arc::new(RealClock::new()),
        };
        read_reused(&ports, self.project, plan, self.prod, scratch)
            .map_err(|error| Box::new(Diagnostic::of_code(error.code(), error.to_string())))
    }
}

/// The current `prod` manifest, for an environment other than `prod`, read with `original`,
/// the configuration of every environment (MG-REQ-1203.1), whose definitions `request` then
/// reuses (MG-REQ-1203.2), less, in a `dev-*` environment, those of the models whose raw is
/// masked there (MG-REQ-1203.6); `None` for `prod`, or when `prod` has never published. Returns the
/// `MG-1203` diagnostic when it cannot be read.
pub(super) fn prod_of(
    ports: &Ports<'_>,
    read: &ReadProject,
    original: &Configuration,
    request: &mut PlanRequest,
) -> Result<Option<MergusManifest>, Box<Diagnostic>> {
    if ports.env == PROD {
        return Ok(None);
    }
    let prod = prod_manifest(ports.files, &read.root, original)
        .map_err(|error| Box::new(Diagnostic::of_code(error.code(), error.to_string())))?;
    if let Some(prod) = &prod {
        request.reuse = reused_definitions(&read.layout, prod);
        let models = read.models.iter();
        let models = models.map(|model| (model.options.name.as_str(), model.inputs.as_slice()));
        keep_own(ports, models, &original.sources, &mut request.reuse);
    }
    Ok(prod)
}

/// Takes out of `reuse` the models of `models`, each with the tables it reads, that a `dev-*`
/// environment computes from its own raw (MG-REQ-1203.6).
pub(crate) fn keep_own<'m>(
    ports: &Ports<'_>,
    models: impl Iterator<Item = (&'m str, &'m [String])>,
    sources: &[Source],
    reuse: &mut BTreeMap<String, String>,
) {
    if is_dev(ports.env) {
        let own = masked_models(&models.collect::<Vec<_>>(), sources);
        reuse.retain(|model, _| !own.contains(model));
    }
}

/// `plan` adopted by `cycle` (MG-REQ-0707.2), with the pinned result of each model it reuses
/// from `prod` that a computed step reads (MG-REQ-1203.2); or the diagnostics of a failure.
pub(super) fn adopt<'p>(
    context: &Context<'_>,
    cycle: &Run<'_>,
    reuse: Option<&Reuse<'_>>,
    plan: &'p Plan,
) -> Result<Result<Adopted<'p>, Vec<Diagnostic>>, CliError> {
    let adopted = match cycle.adopt(plan) {
        Ok(adopted) => adopted,
        Err(error) => return Ok(Err(vec![of_run(&error)?])),
    };
    let Some(reuse) = reuse else {
        return Ok(Ok(adopted));
    };
    Ok(reuse
        .pinned(context, plan, cycle.scratch())
        .map(|pinned| adopted.with_pinned(pinned))
        .map_err(|diagnostic| vec![*diagnostic]))
}
