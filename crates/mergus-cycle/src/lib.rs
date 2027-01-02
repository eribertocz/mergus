//! Run one cycle: plan, compute and preview the models.
//!
//! It runs the cycle of a run (MG-REQ-0701): [`read_project`] is stage 1 and finds every
//! error at once (MG-REQ-0702, MG-REQ-0703); [`plan_project`] is stages 2 and 3; a [`Run`]
//! keeps the scratch directory and the candidates (MG-REQ-0503, MG-REQ-0705), reuses finished
//! work (MG-REQ-0707), executes the plan in stage 5 (MG-REQ-0704) and stops at its
//! [`CancelToken`](mergus_ports::CancelToken) (MG-REQ-0708). The caller gives the work of each
//! model: a [`SqlWork`] for DuckDB, a [`PolarsWork`] for the Polars steps of a `.py` model;
//! the extractions come from `mergus-load`, and `mergus-publish` publishes the candidates.
//! [`check_stores`] refuses a store that is not where the project gives
//! it (MG-REQ-0530).
//!
//! Each model enters its fingerprint and definition hash with its code: a `.sql`
//! model its parsed tree without locations, so a change of form only rebuilds nothing
//! (MG-REQ-1204.1), a `.py` model its text (MG-REQ-1204.2). [`change_classes`] gives the
//! [`ChangeClass`] of each table whose definition differs between two manifests, from their
//! `catalog_schema` documents (MG-REQ-1204.3).
//!
//! [`diff`] compares the current manifests of two environments for `mergus diff`, in six
//! sections: models, schema, schema gate, rows, tests and cost (MG-REQ-1221). [`promote`]
//! points `prod` to the current manifest of an environment that writes to the `prod` store,
//! by compare-and-swap, once [`read_source`] read it and [`check_commit`] found its commit on
//! the promotion branch (MG-REQ-1222 to MG-REQ-1225); [`source_commit`] gives the commit a
//! run is built from (MG-REQ-1209.3).
//!
//! [`StoredResults`] reads the results that the store holds (MG-REQ-0531). [`StepModels`] and
//! [`read_page`] preview a step of a model and the pages of its result (MG-REQ-0680).

#![forbid(unsafe_code)]

mod change;
mod compute;
mod diff;
mod loads;
mod names;
mod places;
mod planning;
mod preview;
mod promote;
mod reported;
mod reuse;
mod run;
mod selection;
mod stages;
mod stop;
mod stored_results;
mod stores;
mod versions;
mod view;

pub use change::{ChangeClass, ManifestSchema, change_classes};
pub use compute::{WorkContext, attach_source};
pub use diff::{DiffError, DiffPorts, DiffProject, diff};

pub use loads::{
    GoesOn, Loaded, Loading, Missing, RawNow, days_since, forget_loads, load_raw, raw_now,
    run_loads,
};
pub use mergus_adapter_ducklake::Version;
pub use places::{check_places, disks_to_tell};
pub use planning::{Asked, PlannedRun, check_run, plan_run, selected};
pub use preview::{
    Page, PreviewedStep, StepModels, StepRequest, as_text, preview_step, read_page, salted,
};
pub use promote::{
    Git, PromoteError, PromotePorts, PromoteProject, Promoted, Promotion, Source, check_commit,
    promote, read_source, source_commit,
};
pub use reuse::{MIXED_RUN, MixedRun, Reuse, ReuseError, masked_models, reused, shares_prod_gold};
pub use run::{
    Adopted, CANCELLED_EXIT_CODE, COMPLETE, Executed, Extracted, FileErrors, Found, InPlace,
    InPlaceFile, InPlacePostgres, InPlaceTable, Limit, LimitStop, Limits, ModelTimeStop, ModelWork,
    PolarsModel, PolarsParameter, PolarsSource, PolarsStep, PolarsWork, ReadError, ReadPorts,
    Retries, Run, RunError, RunLock, RunReport, Shaped, Share, Shared, SqlInput, SqlRead, SqlWork,
    StepContext, StepEnd, StepEvents, Work, WorkZone, judge_results, model_wall_times,
    plan_project, publishes, read_laid_out, read_loads, read_project, sharing, with_share,
};
pub use run::{SharedLock, ended, runs_ended, shared_lock, shared_store, store_alone};
pub use selection::{Selected, raw_inputs, select};
pub use stages::{Ran, Rows, RunProgress, Stage, run_stages};
pub use stop::{
    CycleError, Stop, project_diagnostic, publication_diagnostics, secret_diagnostic,
    warning_diagnostic,
};
pub use stored_results::{StoredResults, needed_results};
pub use stores::{MANIFEST_ELSEWHERE, check_stores, move_names, named_elsewhere, stores};
pub use versions::{version_at, versions};
pub use view::{CyclePorts, ProjectView, named_model, readers, seen};

use view::find_model;
