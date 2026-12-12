//! What a run in an environment other than `prod` reuses from `prod` (MG-REQ-1203).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::RealClock;
use mergus_project::{Configuration, PROD};
use mergus_runtime::{
    Adopted, ProdProject, ReadProject, ReusePorts, Run, check_shared_writes, prod_manifest,
    read_reused, reused_definitions,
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
    /// (MG-REQ-1202.2).
    pub(super) fn shared_write(&self, plan: &Plan) -> Option<Diagnostic> {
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
/// reuses (MG-REQ-1203.2); `None` for `prod`, or when `prod` has never published. Returns the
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
    }
    Ok(prod)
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
