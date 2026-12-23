//! What a run in an environment other than `prod` reuses from `prod` (MG-REQ-1203).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::RealClock;
use mergus_project::{Configuration, PROD, Source, is_dev, read_layout};
use mergus_runtime::{
    Adopted, ProdProject, ReadProject, ReusePorts, Run, check_shared_writes, masked_models,
    prod_manifest, read_reused, reused_definitions, shares_prod_gold,
};

use super::of_run;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::models::Project;
use crate::run::Ports;
use crate::validate::collect;
use crate::work::Context;

/// What an environment other than `prod` reuses: the current `prod` manifest, and the
/// project as `prod` sees it (MG-REQ-1203).
pub(crate) struct Reuse<'a> {
    prod: &'a MergusManifest,
    project: ProdProject<'a>,
}

impl<'a> Reuse<'a> {
    /// What `read` reuses from `prod`, whose gold `original`, the configuration of every
    /// environment, gives.
    pub(crate) fn new(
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

    /// The pinned result of each reused model of `plan` that a computed step reads, or that is
    /// in `tested`, those the tests of the run name, written into the run's `scratch` directory
    /// (MG-REQ-1203.2, MG-REQ-0803.4), or the `MG-1203` diagnostic.
    pub(crate) fn pinned(
        &self,
        context: &Context<'_>,
        (plan, tested): (&Plan, &BTreeSet<String>),
        scratch: &Path,
    ) -> Result<BTreeMap<String, PathBuf>, Box<Diagnostic>> {
        let ports = ReusePorts {
            files: context.ports.files,
            database: context.database,
            // The DuckLake adapter reads its clock only to expire snapshots, which a pinned
            // read never does.
            clock: Arc::new(RealClock::new()),
        };
        read_reused(&ports, self.project, plan, (self.prod, tested), scratch)
            .map_err(|error| Box::new(Diagnostic::of_code(error.code(), error.to_string())))
    }
}

/// The current `prod` manifest, for an environment other than `prod`, read with `original`,
/// the configuration of every environment (MG-REQ-1203.1), whose definitions `request` then
/// reuses (MG-REQ-1203.2), less, in a `dev-*` environment, those of the models whose raw is
/// masked there (MG-REQ-1203.6); `None` for `prod`, or when `prod` has never published. Returns the
/// `MG-1203` diagnostic when it cannot be read.
pub(crate) fn prod_of(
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

/// The definitions an environment other than `prod` reuses from the current `prod` manifest
/// of `project` (MG-REQ-1203.1), less those a `dev-*` one computes
/// itself (MG-REQ-1203.6); none for `prod`, or when `prod` has never
/// published. The diagnostics are those of the `MG-1203` failure, or of the layout.
///
/// # Errors
///
/// Fails when the layout cannot be read.
pub(crate) fn reused(
    ports: &Ports<'_>,
    project: &Project,
    configuration: &Configuration,
) -> Result<Result<BTreeMap<String, String>, Vec<Diagnostic>>, CliError> {
    if ports.env == PROD {
        return Ok(Ok(BTreeMap::new()));
    }
    let root = project.root.as_path();
    let prod = match prod_manifest(ports.files, root, configuration) {
        Ok(Some(prod)) => prod,
        Ok(None) => return Ok(Ok(BTreeMap::new())),
        Err(error) => {
            let diagnostic = Diagnostic::of_code(error.code(), error.to_string());
            return Ok(Err(vec![diagnostic]));
        }
    };
    let mut diagnostics = Vec::new();
    let Some(layout) = collect(read_layout(ports.files, root), &mut diagnostics)? else {
        return Ok(Err(diagnostics));
    };
    let mut reuse = reused_definitions(&layout, &prod);
    let models = project.models.iter();
    let models = models.map(|model| (model.name(), model.inputs.as_slice()));
    keep_own(ports, models, &configuration.sources, &mut reuse);
    Ok(Ok(reuse))
}

/// Takes out of `reuse` the models of `models`, each with the tables it reads, that a `dev-*`
/// environment computes from its own raw (MG-REQ-1203.6).
fn keep_own<'m>(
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
/// from `prod` that a computed step reads (MG-REQ-1203.2) or that is in `tested`; or the
/// diagnostics of a failure.
pub(super) fn adopt<'p>(
    context: &Context<'_>,
    cycle: &Run<'_>,
    reuse: Option<&Reuse<'_>>,
    (plan, tested): (&'p Plan, &BTreeSet<String>),
) -> Result<Result<Adopted<'p>, Vec<Diagnostic>>, CliError> {
    let adopted = match cycle.adopt(plan) {
        Ok(adopted) => adopted,
        Err(error) => return Ok(Err(vec![of_run(&error)?])),
    };
    let Some(reuse) = reuse else {
        return Ok(Ok(adopted));
    };
    Ok(reuse
        .pinned(context, (plan, tested), cycle.scratch())
        .map(|pinned| adopted.with_pinned(pinned))
        .map_err(|diagnostic| vec![*diagnostic]))
}
