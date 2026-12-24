//! The run cycle: stage 1 reads, stages 2 to 4 plan and gate, stage 5 executes within the
//! run's limits, all through ports, with the work zone and the candidates kept as MG-REQ-0503
//! and MG-REQ-0705 say, and the finalizer at the end (MG-REQ-0709, MG-REQ-0718).

mod adopted;
mod cancel;
mod candidate;
mod checksum;
mod copy;
mod cycle;
mod deadline;
mod error;
mod events;
mod execute;
mod handover;
mod job;
mod limits;
mod owners;
mod plan;
mod polars_work;
mod progress;
mod proof;
mod raw_rows;
mod read;
mod read_errors;
mod report;
mod result_tests;
mod share;
mod sql_work;
mod work;
mod work_zone;

pub use adopted::Adopted;
pub use cancel::{CANCELLED_EXIT_CODE, CancelToken};
pub(crate) use candidate::Candidates;
pub use candidate::{CANDIDATES, COMPLETE, PREVIEWS, RESULT};
pub use cycle::Run;
pub use error::{RunError, StepFailure};
pub use events::{StepEnd, StepEvents};
pub use execute::Executed;
pub use handover::WorkZone;
pub use limits::{Limit, LimitStop, Limits, ModelTimeStop, model_wall_times};
pub(crate) use owners::discard;
pub use plan::{add_uses, plan_models, plan_project, with_macros};
pub use polars_work::{
    PolarsModel, PolarsParameter, PolarsSource, PolarsStep, PolarsWork, stored_schema,
};
pub use proof::{Found, publishes};
pub use read::{ReadError, ReadModel, ReadPorts, ReadProject, read_project};
pub use read_errors::FileErrors;
pub use report::RunReport;
pub use result_tests::{ResultRecord, ResultTests, ResultVerdict, TestedResult};
pub use share::{Share, Shared, sharing};
pub use sql_work::{
    InPlace, InPlaceFile, InPlacePostgres, InPlaceTable, SqlCatalog, SqlInput, SqlWork,
};
pub use work::{BytesScanned, Extraction, ModelWork, RawSnapshot, StepContext, Work};
pub use work_zone::{RUNS, RunLock, scratch_dir};
