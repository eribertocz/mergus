//! Deterministic simulator.
//!
//! Every port of `mergus-ports` has a simulated implementation here (MG-REQ-0131). Each one
//! is created with a seed and a fault plan; the same seed and the same calls give the same
//! results. Nothing here touches the outside world.
//!
//! A [`Simulator`] drives a [`Scenario`] from a seed: it replays a run step by step and
//! shrinks a failing run to a minimal case that still fails (MG-REQ-0162). Simulated time
//! advances without waiting (MG-REQ-0163).
//!
//! A [`WrittenModel`] gives the files of a model, its declaration and its code, for the projects
//! of the tests (MG-REQ-0600).

#![forbid(unsafe_code)]

mod clock;
mod crash;
mod database;
mod ducklake;
mod environment;
mod fault;
mod file_system;
mod keychain;
mod network;
mod object_store;
mod operations;
mod process;
mod python;
mod python_installer;
mod random;
mod rng;
mod scenarios;
mod schedule;
mod simulation;
mod source;
mod spawn;
mod sql_parser;
mod written;

pub use clock::{ClockFaults, SimClock};
pub use crash::{CrashTiming, CrashingDatabase, CrashingFileSystem, CrashingObjectStore, SimCrash};
pub use database::{CreatedTable, DatabaseFaults, SimDatabase};
pub use ducklake::{DuckLakeFaults, SimDuckLake};
pub use environment::SimEnvironment;
pub use fault::{CrashPoint, FaultClass};
pub use file_system::{FileSystemFaults, SimFileSystem};
pub use keychain::SimKeychain;
pub use network::{NetworkFaults, SimNetwork, TcpHandler};
pub use object_store::{ObjectStoreFaults, SimObjectStore};
pub use operations::{SeenDatabase, SimOperations};
pub use process::SimProcess;
pub use python::{SimPython, allow_confined};
pub use python_installer::SimPythonInstaller;
pub use random::SimRandom;
pub use rng::Rate;
pub use scenarios::{Coverage, Reached, SeedFailure, run_seeds};
pub use schedule::{SimScheduler, SimTriggers, Turn};
pub use simulation::{Failure, Outcome, Replay, Scenario, Simulator, StepRecord, Violation};
pub use source::{SimSourceConnector, SourceFaults};
pub use spawn::{SimChildScript, SimSpawner};
pub use sql_parser::SimSqlParser;
pub use written::WrittenModel;
