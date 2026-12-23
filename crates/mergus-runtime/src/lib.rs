//! Run cycle and scheduling; wires ports to crates.
//!
//! In this phase the crate turns the storage of each zone of `project.toml` (`[raw]`, `[gold]`
//! and `[ops]`), as `mergus-project` has validated it, into the settings DuckLake needs:
//!
//! - [`zone_storage`] gives each zone its [`ZoneStorage`]: the [`Catalog`] and its attach
//!   string, the data path and the [`Clients`] of its [`Profile`], from `location` alone, or
//!   from the `catalog` and `data_path` that override them (MG-REQ-0521);
//! - [`check_storage`] returns a [`StorageProblem`] when raw and gold would sit behind the
//!   same credentials (MG-REQ-0501).
//!
//! It writes raw (MG-REQ-0511, MG-REQ-0512, MG-REQ-0515, MG-REQ-0518):
//!
//! - [`open_raw`] opens the DuckLake adapter of the raw zone with its catalog attached
//!   encrypted, and refuses an unencrypted catalog or a local one inside the project;
//! - [`write_raw`] writes one [`RawLoad`] into `raw.<source>__<table>__changes` and
//!   `raw.<source>__<table>` in one commit, with the source's native types and the metadata
//!   columns.
//!
//! It keeps the load registry and the retention of raw (MG-REQ-0513, MG-REQ-0514,
//! MG-REQ-0516, MG-REQ-0517):
//!
//! - [`load_raw`] writes a load into raw, then records it in `ops.loads` with
//!   [`record_load`], failed or not; [`load_raw_off`] records the extraction of a source with
//!   `raw = false` and writes nothing to raw; [`last_watermark`] is where the next load starts;
//! - [`expire_raw`] expires raw, as maintenance only, with [`raw_retention`]: the longest
//!   retention of the sources that keep raw, 30 days by default.
//!
//! [`load_table`] loads an incremental table by chunks, each a commit, records it only once
//! its last commit is done, and resumes an interrupted load from its last committed chunk
//! (MG-REQ-0412, MG-REQ-0413, MG-REQ-0415, MG-REQ-0418, MG-REQ-0420, MG-REQ-0143). It applies
//! the source's `[pii]` decisions to every chunk before raw is written (MG-REQ-1031), with
//! the key [`RunInputs::open`] resolves once, before any source is read (MG-REQ-1033.1).
//!
//! [`load_files`] loads a table of a `files` source: content decides what is read, each file
//! read is one commit, the current table is defined by file, `ops.load_files` records
//! every file considered, and `ops.raw_columns` the name each new raw column holds
//! (MG-REQ-0453 to MG-REQ-0459).
//!
//! Both pass the columns raw does not have, with no `[pii]` decision, through the PII
//! detector: one that looks personal never reaches raw and is a [`HeldColumn`], an `MG-1008`
//! warning; one that passes is a [`PassedColumn`] line of the report (MG-REQ-0406).
//!
//! It runs the cycle of a run (MG-REQ-0701): [`read_project`] is stage 1 and finds every
//! error at once (MG-REQ-0702, MG-REQ-0703); [`plan_project`] is stages 2 and 3; a [`Run`]
//! keeps the scratch directory and the candidates (MG-REQ-0503, MG-REQ-0705), reuses finished
//! work (MG-REQ-0707), executes the plan in stage 5 (MG-REQ-0704) and stops at its
//! [`CancelToken`] (MG-REQ-0708). The caller gives the work of each model: a [`SqlWork`] for
//! DuckDB, a [`PolarsWork`] for the Polars steps of a `.py` model.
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
//! Stage 6 is [`publish`]: the eight steps of MG-REQ-0901 in order, stopping at the first
//! failure, the pointer last, so a run publishes every table or none (MG-REQ-0902); it is the
//! only writer of gold (MG-REQ-0502). [`plan_levels`] gives each gold table its level at
//! stage 2 (MG-REQ-0911), which the manifest stores, and [`guarantee`] its guarantee
//! (MG-REQ-0522). [`expire_gold`] keeps every version a manifest inside the rollback window
//! references (MG-REQ-0904). [`run_checks`] runs Menura's integrity checks, except those of
//! kind `summary`, on a session where [`pin_sources`] makes each source name read its pinned
//! version: zero rows pass, only the row count is reported, and a check that errors or runs
//! past [`CHECK_TIME_LIMIT`] is omitted with an `MG-0210` warning (MG-REQ-0234,
//! MG-REQ-0235). Step 4 builds each summary from its check of kind `summary`, commits them
//! in one more snapshot and runs their checks on it (MG-REQ-0237, MG-REQ-0258.2).
//!
//! A run publishes with [`publish_run`] once stage 5 has no failed step (MG-REQ-0719): the gold
//! models of the plan from their candidates, with the tests, the integrity checks of the
//! project's Ossie model and the catalog documents built from the project. Each quality output
//! is a [`QualityRecord`] its [`QualityRecorder`] gets as it ends, before the gate decides: the
//! result of each test and integrity check (MG-REQ-0813), the sample of the failing rows of
//! each test (MG-REQ-0815), the [`ColumnProfile`] of every column of every candidate
//! (MG-REQ-0818) and, when no test blocks, the volume and freshness monitors of every gold
//! table of the plan on its [`MonitorHistory`] (MG-REQ-0817).
//! [`publication_target`] tells, before anything is executed, whether a run publishes and
//! refuses one that cannot (MG-REQ-0719.4 to .6). [`manifest_chain`] walks the manifest chain
//! of an environment for `mergus audit verify` (MG-REQ-1054.3); [`current_manifest`] reads the
//! manifest its pointer names (MG-REQ-1229).
//!
//! Stage 6, step 1, checks the schema gate with [`schema_gate`], before anything is committed
//! (MG-REQ-0720.2): the candidate `catalog_schema` described from the candidates, against
//! the vendored JSON Schema of the pinned Menura release (MG-REQ-0210.1), then Menura
//! `validate` on it, blocking on its errors and new `W0*` warnings (MG-REQ-0210.2,
//! MG-REQ-0232). Stage 6 writes no catalog document that does not match its vendored schema.
//!
//! [`RunInputs::open`] prepares what stage 5 extracts before any segment: the tables and seeds
//! the plan reads, from raw and ops opened with [`open_raw`] and [`open_ops`], with the
//! columns each gives the models that read it (MG-REQ-0704, MG-REQ-0645, MG-REQ-0517).
//! [`Intermediates`] stores the intermediates with `materialize = true` in the raw store, apart
//! from the raw tables (MG-REQ-0526).

#![forbid(unsafe_code)]

pub mod command;
#[doc(hidden)]
#[allow(
    missing_docs,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    reason = "MG-REQ-0116: `mergus-cli` still reaches what is not behind the command API yet; \
              the last command that moves makes this module private (#810)"
)]
pub mod commands;

mod upkeep;

mod change;
mod chunk_finish;
mod chunk_load;
mod chunk_names;
mod chunk_read;
mod chunk_rows;
mod chunk_step;
mod diff;
mod encrypted;
mod file_current;
mod file_describe;
mod file_error;
mod file_load;
mod file_names;
mod file_pii;
mod file_plan;
mod file_prepare;
mod file_read;
mod file_registry;
mod file_resume;
mod file_rows;
mod file_sample;
mod file_step;
mod file_types;
mod file_write;
mod freshness;
mod held;
mod inputs;
mod intermediate;
mod leak;
mod lease;
mod load_error;
mod manifest_chain;
mod mask;
mod pii;
mod pii_labels;
mod preview;
mod problem;
mod promote;
mod publish;
mod raw_error;
mod raw_load;
mod raw_open;
mod raw_reads;
mod raw_rows;
mod raw_scan;
mod raw_write;
mod registry;
mod registry_read;
mod retention;
mod reuse;
mod rollback;
mod run;
mod schedule;
mod schema_gate;
mod separate;
mod stage6;
mod steps;
mod unclassified;
mod watermarks;
mod zone;

pub use change::{ChangeClass, ManifestSchema, change_classes, model_code};
pub use chunk_load::{LoadOutcome, Stores, TableLoad, finished_changes, load_table};
pub use diff::{DiffError, DiffPorts, DiffProject, diff};
pub use file_error::FileLoadError;
pub use file_load::{FileLoad, FileOutcome, FilePorts, load_files};
pub use file_names::RAW_COLUMNS;
pub use file_registry::{FileRecord, FileStatus, LOAD_FILES};
pub use freshness::{
    FRESH_WITHOUT_RAW, FreshTable, Judged, add, breaches, fresh_duration, fresh_tables,
    fresh_without_raw, judge, raw_tables, with_loads,
};
pub use held::{Detected, HeldColumn, PassedColumn, RequiredColumn};
pub use inputs::{
    Attach, CatalogSecrets, InputError, InputPorts, InputStores, LoadReport, RawOffTable, RunInputs,
};
pub use intermediate::{IntermediatePorts, Intermediates, first_stored, needed_results};
pub use lease::{
    Detached, GRACE, Held, LEASE_HELD, LEASE_LOST, LEASE_TERM, LeaseError, PointerLease,
    RENEW_EVERY, Taker, acquire, gold_catalog, live_for_reader,
};
pub use load_error::LoadError;
pub use manifest_chain::{
    BrokenManifest, ManifestChain, ManifestChainError, current_manifest, manifest_chain,
    stale_tables,
};
pub use mergus_engine_duckdb::column_type;
/// The allowlisted environment of the Python child of a run (MG-REQ-0688.4), which the
/// caller locates the interpreter with.
pub use mergus_engine_polars::child_environment;
pub use mergus_quality::{CheckContext, Rewritten, TestTables, model_tests, rewrite_checks};
pub use pii_labels::{PiiModel, ProjectPii};
pub use preview::{Page, StepModels, as_text, read_page, salted};
pub use problem::StorageProblem;
pub use promote::{
    NEVER_PUBLISHED, NOT_ON_BRANCH, NOT_PROD_STORE, PROD_MOVED_AGAIN, PromoteError, PromotePorts,
    PromoteProject, Promoted, Promotion, Source, check_commit, on_branch, promote, read_source,
    source_commit,
};
pub use publish::{
    BuiltSummary, SUMMARY_GRAIN, SUMMARY_MEMBER_MISSING, Summaries, SummaryPlan, SummaryRows,
};
pub use publish::{
    CHECK_OMITTED, CHECK_TIME_LIMIT, CheckEvent, CheckResult, CheckSession, CheckStatus, Documents,
    ExpireError, GOLD_STORAGE, GoldTable, Guarantee, INTEGRITY_BLOCKED, Integrity, OmitCause,
    OmittedCheck, Previous, PublicationChecks, PublicationStep, PublishError, Published, Stage6,
    TableMode, TableTests, UNSTORABLE_TYPE, Verified, expire_gold, gold_capabilities, guarantee,
    pin_sources, plan_levels, publish, run_checks, table_level, test_candidates,
};
pub use raw_error::RawError;
pub use raw_load::{Watermarks, load_raw, load_raw_off, load_raw_off_failed};
pub use raw_open::{
    OPS_ALIAS, RAW_ALIAS, open_ops, open_raw, raw_catalog, raw_snapshot, take_raw_snapshot,
};
pub use raw_scan::measure_raw;
pub use raw_write::{RawLoad, write_raw};
pub use registry::{
    LOADS, LoadMode, LoadRecord, LoadResult, last_watermark, new_load_id, record_load,
};
pub use registry_read::{LastLoad, TableLoads, table_loads};
pub use retention::{
    DEFAULT_RETENTION, expire_intermediates, expire_raw, keeps_raw, raw_off_sources, raw_retention,
    show_retention, source_retention,
};
pub use reuse::{
    MIXED_RUN, MixedRun, PROD_UNREADABLE, ProdProject, ReuseError, ReusePorts, SHARED_TABLE,
    check_shared_writes, masked_models, mixed_run, prod_manifest, read_reused, reused_definitions,
    reused_entry, shares_prod_gold,
};
pub use rollback::{
    NO_PREVIOUS_MANIFEST, PREVIOUS_EXPIRED, ROLLBACK_MOVED, RollbackError, RollbackPlan,
    find_rollback, roll_back,
};
pub use run::{
    Adopted, BytesScanned, CANCELLED_EXIT_CODE, CANDIDATES, COMPLETE, CancelToken, Executed,
    Extraction, FileErrors, InPlace, InPlaceFile, InPlacePostgres, InPlaceTable, Limit, LimitStop,
    Limits, ModelTimeStop, ModelWork, PREVIEWS, PolarsModel, PolarsParameter, PolarsSource,
    PolarsStep, PolarsWork, RESULT, RUNS, RawSnapshot, ReadError, ReadModel, ReadPorts,
    ReadProject, Run, RunError, RunLock, RunReport, SqlCatalog, SqlInput, SqlWork, StepContext,
    StepEnd, StepEvents, StepFailure, Work, WorkZone, add_uses, model_wall_times, plan_models,
    plan_project, read_project, scratch_dir, stored_schema, with_macros,
};
pub use schedule::{
    AttachSource, Decision, DueCheck, HeldBy, InProgress, ListedFile, NOT_SCHEDULED, Pending,
    Registry as TriggerRegistry, Retry, SCHEDULED, SCHEDULER_RUNNING, ScheduleError, ScheduleFiles,
    ScheduleOutput, ScheduleState, ScheduleWorld, ScheduledTable, Scheduler, SchedulerPorts,
    Signals, SourceCheck, StatusFacts, TableDecision, Tick, TriggerCheck, TriggerState, WhyFacts,
    WhyRun, check_source, check_source_in, due_checks, schedule_status, tick, why_document,
};
pub use schema_gate::{
    PublishedSchema, SCHEMA_GATE_BLOCKED, SCHEMA_GATE_FORCED, SchemaChange, SchemaForce,
    SchemaGateError, schema_gate,
};
pub use separate::check_storage;
pub use stage6::{
    CLOUD_GOLD, ColumnProfile, MonitorHistory, NO_OSSIE_MODEL, NoRecorder, PublishTarget,
    QualityRecord, QualityRecorder, RunPublication, TargetError, publication_target, publish_run,
};
pub use steps::{EditedModel, edit_model_steps, save_python_model};
pub use unclassified::UnclassifiedPii;
pub use watermarks::last_watermarks;
pub use zone::{Catalog, Clients, Profile, Zone, ZoneStorage, zone_storage};
