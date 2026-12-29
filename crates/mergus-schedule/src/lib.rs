//! Decide when the models run, and keep the state of the schedule.
//!
//! A [`Scheduler`] is the one process that starts runs by itself, for one environment
//! (MG-REQ-0748). Once a minute it judges the freshness of the gold tables (MG-REQ-0731,
//! MG-REQ-0732) and the triggers (MG-REQ-0733) through its [`ScheduleWorld`], and [`tick`]
//! decides: at most one run at a time, as a child process, with the triggers that fire
//! meanwhile in one pending run (MG-REQ-0735). A run that ends with a transient error is
//! retried (MG-REQ-0736), and repeated failed runs pause the schedule (MG-REQ-0737).
//!
//! The [`ScheduleState`] survives a restart (MG-REQ-0749); `mergus schedule pause` and `resume`
//! change it through its [`ScheduleFiles`], and [`schedule_status`] tells it (MG-REQ-0750).
//! [`why_document`] tells the last decision about one model and the facts behind it
//! (MG-REQ-0740).

#![forbid(unsafe_code)]

mod checks;
mod child;
mod codec;
mod decision;
mod driver;
mod error;
mod outcome;
mod state;
mod status;
mod tick;
mod why;
mod world;

pub use decision::{HeldBy, ScheduledTable, TableDecision};
pub use driver::{ScheduleOutput, Scheduler, SchedulerPorts, Signals};
pub use error::{NOT_SCHEDULED, SCHEDULED, SCHEDULER_RUNNING, ScheduleError};
pub use state::{
    InProgress, Pending, Retry, ScheduleFiles, ScheduleState, StateStore, TriggerState,
};
pub use status::{StatusFacts, schedule_status};
pub use tick::{Decision, DueCheck, Tick, due_checks, recorded, tick};
pub use why::{WhyFacts, WhyRun, why_document};
pub use world::ScheduleWorld;
