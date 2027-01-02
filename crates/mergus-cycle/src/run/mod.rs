//! The run cycle: stage 1 reads, stages 2 to 4 plan and gate, stage 5 executes within the
//! run's limits, all through ports, with the work zone and the candidates kept as MG-REQ-0503
//! and MG-REQ-0705 say, and the finalizer at the end (MG-REQ-0709, MG-REQ-0718).

mod adopted;
mod cancel;
mod candidate;
mod copy;
mod cycle;
mod deadline;
mod error;
mod events;
mod execute;
mod extract;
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
mod read_loads;
mod report;
mod result_tests;
mod share;
mod shared_lock;
mod sql_work;
mod work;
mod work_zone;

pub use adopted::Adopted;
pub use cancel::CANCELLED_EXIT_CODE;
pub use candidate::COMPLETE;
pub use cycle::Run;
pub use error::RunError;
pub use events::{StepEnd, StepEvents};
pub use execute::Executed;
pub use extract::{Extracted, Retries};
pub use handover::WorkZone;
pub use limits::{Limit, LimitStop, Limits, ModelTimeStop, model_wall_times};
pub use plan::plan_project;
pub(crate) use polars_work::given_as;
pub use polars_work::{PolarsModel, PolarsParameter, PolarsSource, PolarsStep, PolarsWork};
pub use proof::{Found, judge_results, publishes};
pub use read::{ReadError, ReadPorts, read_laid_out, read_project};
pub use read_errors::FileErrors;
pub use read_loads::read_loads;
pub use report::RunReport;
pub use share::{Share, Shared, sharing, with_share};
pub use shared_lock::{SharedLock, ended, shared_lock, shared_store, store_alone};
pub(crate) use sql_work::broken;
pub use sql_work::{
    InPlace, InPlaceFile, InPlacePostgres, InPlaceTable, Shaped, SqlInput, SqlRead, SqlWork,
};
pub use work::{ModelWork, StepContext, Work};
pub use work_zone::{RunLock, runs_ended};
