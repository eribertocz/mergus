//! Run one cycle: plan, compute and preview the models, when their schedule says.
//!
//! It runs the cycle of a run (MG-REQ-0701): [`read_project`] is stage 1 and finds every
//! error at once (MG-REQ-0702, MG-REQ-0703); [`plan_project`] is stages 2 and 3; a [`Run`]
//! keeps the scratch directory and the candidates (MG-REQ-0503, MG-REQ-0705), reuses finished
//! work (MG-REQ-0707), executes the plan in stage 5 (MG-REQ-0704) and stops at its
//! [`CancelToken`](mergus_ports::CancelToken) (MG-REQ-0708). The caller gives the work of each
//! model: a [`SqlWork`] for DuckDB, a [`PolarsWork`] for the Polars steps of a `.py` model;
//! the extractions come from `mergus-load`, and `mergus-publish` publishes the candidates.
//! [`check_storage`] returns a [`StorageProblem`] when raw and gold would sit behind the same
//! credentials (MG-REQ-0501).
//!
//! [`edit_model_steps`] adds, edits, renames, moves or deletes a step of a `.sql` model and
//! [`save_python_model`] saves the text of a `.py` one (MG-REQ-0377); each writes the file of
//! the model and gives its [`EditedModel`]: its steps and its errors.
//!
//! Each model enters its fingerprint and definition hash with its [`model_code`]: a `.sql`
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
//! run is built from (MG-REQ-1209.3). [`roll_back`] moves the pointer of an environment back
//! to the first earlier manifest never withdrawn, which [`find_rollback`] finds (MG-REQ-1226).
//!
//! [`manifest_chain`] walks the manifest chain of an environment for `mergus audit verify`
//! (MG-REQ-1054.3); [`current_manifest`] reads the manifest its pointer names (MG-REQ-1229).
//!
//! [`Intermediates`] stores the intermediates with `materialize = true` in the raw store, apart
//! from the raw tables (MG-REQ-0526). [`StepModels`] and [`read_page`] preview a step of a
//! model and the pages of its result (MG-REQ-0680).
//!
//! A [`Scheduler`] runs the schedule of one environment (MG-REQ-0748): at each [`tick`] it
//! judges freshness and triggers through its [`ScheduleWorld`] and starts at most one run; its
//! [`ScheduleState`] survives a restart (MG-REQ-0749).

#![forbid(unsafe_code)]

mod change;
mod compute;
mod diff;
mod intermediate;
mod manifest_chain;
mod planning;
mod preview;
mod problem;
mod promote;
mod reuse;
mod rollback;
mod run;
mod schedule;
mod selection;
mod separate;
mod stages;
mod steps;
mod stop;
mod view;

pub use change::{ChangeClass, ManifestSchema, change_classes, model_code};
pub use compute::{WorkContext, attach_source, run_parameters};
pub use diff::{DiffError, DiffPorts, DiffProject, diff};
pub use intermediate::{IntermediatePorts, Intermediates, first_stored, needed_results};
pub use manifest_chain::{
    BrokenManifest, ManifestChain, ManifestChainError, current_manifest, manifest_chain,
    stale_tables,
};
pub use planning::{Asked, PlannedRun, check_run, plan_run, selected};
pub use preview::{
    MERGUS, Page, PreviewedStep, StepModels, StepRequest, as_text, preview_step, read_page, salted,
};
pub use problem::StorageProblem;
pub use promote::{
    PromoteError, PromotePorts, PromoteProject, Promoted, Promotion, Source, check_commit, promote,
    read_source, source_commit,
};
pub use reuse::{
    MIXED_RUN, MixedRun, Reuse, ReuseError, masked_models, mixed_run, prod_manifest, reused,
    shares_prod_gold,
};
pub use rollback::{RollbackError, RollbackPlan, find_rollback, roll_back};
pub use run::{
    Adopted, CANCELLED_EXIT_CODE, COMPLETE, Executed, FileErrors, InPlace, InPlaceFile,
    InPlacePostgres, InPlaceTable, Limit, LimitStop, Limits, ModelTimeStop, ModelWork, PolarsModel,
    PolarsParameter, PolarsSource, PolarsStep, PolarsWork, ReadError, ReadPorts, Run, RunError,
    RunLock, RunReport, SqlInput, SqlWork, StepContext, StepEnd, StepEvents, Work, WorkZone,
    add_uses, model_wall_times, plan_models, plan_project, read_project, stored_schema,
    with_macros,
};
pub use schedule::{
    Decision, DueCheck, HeldBy, InProgress, NOT_SCHEDULED, Pending, Retry, SCHEDULED,
    SCHEDULER_RUNNING, ScheduleError, ScheduleFiles, ScheduleOutput, ScheduleState, ScheduleWorld,
    ScheduledTable, Scheduler, SchedulerPorts, Signals, StatusFacts, TableDecision, Tick,
    TriggerState, WhyFacts, WhyRun, due_checks, schedule_status, tick, why_document,
};
pub use selection::{Selected, select};
pub use separate::check_storage;
pub use stages::{Loads, Ran, RunProgress, Stage, run_stages};
pub use steps::{EditedModel, edit_model_steps, save_python_model};
pub use stop::{CycleError, Stop, project_diagnostic, secret_diagnostic, warning_diagnostic};
pub use view::{CyclePorts, ProjectView, find_model, readers, seen};
