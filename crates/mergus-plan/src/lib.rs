//! Resolve, order and fingerprint the work; produce the plan.
//!
//! [`plan`] takes the models of the read project, as [`PlanModel`]s, and what only the caller
//! knows, as a [`PlanRequest`]: the selected models, the fingerprints of the available results,
//! the versions of raw inputs and engines, the environment and `max_parallel` (MG-REQ-0744.1).
//! It returns the [`Plan`], a `mergus_plan` document valid against its schema and identified
//! by its hash (MG-REQ-0714, MG-REQ-0742, MG-REQ-0743).
//!
//! Each model gets a [`fingerprint`] (MG-REQ-0711) and a definition hash, both of its code:
//! for a `.sql` model the [`sql_code`] of its parsed tree, so that a change of form only
//! changes neither (MG-REQ-1204.1), for a `.py` model its text (MG-REQ-1204.2). The
//! definition hash names its physical table ([`physical_name`], MG-REQ-1201); a selected
//! model whose fingerprint is available, or whose definition equals the one the request
//! reuses, is skipped (MG-REQ-0712,
//! MG-REQ-0744.2, MG-REQ-1203.2); steps of the same depth are cut into
//! parallel groups of at most `max_parallel` (MG-REQ-0716, MG-REQ-0744.3); stale models left
//! out of the selection are listed with the selector that includes them (MG-REQ-0717,
//! MG-REQ-0745). Only ordered collections are used, so the same inputs give the same bytes
//! (MG-REQ-0005, MG-REQ-0715).
//!
//! [`evaluate`] runs every [`Gate`] of stage 4 and returns a [`GateReport`]; stage 5 needs the
//! [`Cleared`] that [`GateReport::clear`] refuses, with every error of every gate, when any
//! gate blocks (MG-REQ-0720, MG-REQ-0722). The credentials gate reads, for each
//! [`RequiredSecret`], the [`Existence`] the caller found, and never sees a value
//! (MG-REQ-0721).
//!
//! Each model with [`ModelStep`]s gets its segments: consecutive steps of one [`Engine`]
//! fused (MG-REQ-0631); [`segment`] also finds the columns that cross between segments, and
//! only those (MG-REQ-0632). Each boundary crosses as Arrow batches
//! (MG-REQ-0679.6), and each Polars segment runs at the highest level available (MG-REQ-0635).
//!
//! Each model is refreshed as its options say ([`refresh`]): `full` by default;
//! `incremental` by period, writing the affected periods the caller gives, merged and sorted
//! (MG-REQ-0652), with the last `lookback` periods up to the run start the caller gives
//! (MG-REQ-0655), or by key (MG-REQ-0653); `history` with its `key`, `by` and `deletes`
//! (MG-REQ-0661). A [`Backfill`] adds its range, widened to whole periods (MG-REQ-0657).
//! [`Plan::storage`] says where each result is stored (MG-REQ-0389). A stored intermediate is
//! skipped when the row of its table has its fingerprint, whatever the other available results
//! ([`StoredTable`], MG-REQ-0526.3).
//!
//! [`column_lineage`] gives the [`ColumnLineage`] of a SQL model from its parsed tree: the
//! input columns each output column references (MG-REQ-1035.2), or none resolved
//! (MG-REQ-1035.3).
//!
//! A step of the plan that fails is a [`StepFailure`], whichever crate runs it.
//!
//! The crate is pure: it performs no I/O (MG-REQ-0004).

#![forbid(unsafe_code)]

mod build;
mod code;
mod definition;
mod error;
mod execution;
mod fingerprint;
mod form;
mod gate;
mod graph;
mod incremental;
mod input;
mod lineage;
mod lineage_inputs;
mod period;
mod refresh;
mod segment;
mod step_failure;

pub use build::{Plan, plan};
pub use code::sql_code;
pub use definition::{PHYSICAL_SUFFIX, physical_name, stored_name};
pub use error::{PlanError, RefreshError};
pub use fingerprint::{FingerprintInputs, fingerprint};
pub use form::{Form, form_of};
pub use gate::{
    Blocked, Cleared, Existence, Gate, GateCheck, GateError, GateInput, GateReport, GateResult,
    RequiredSecret, evaluate,
};
pub use input::{
    Backfill, DEFAULT_MAX_PARALLEL, PlanModel, PlanRequest, StoredTable, effective_config, lf_text,
};
pub use lineage::{ColumnLineage, InputColumn, LineageEntry, column_lineage};
pub use period::{Grain, Instant, Range};
pub use refresh::{By, Deletes, Refresh, Storage, refresh, storage};
pub use segment::{
    ColumnRead, Crossing, CrossingColumn, Engine, Fused, ModelStep, OutputColumn, Segments, segment,
};
pub use step_failure::StepFailure;
