//! The real implementations, compiled only with the feature `real` (MG-REQ-0133).
//!
//! Only `mergus-runtime`, `mergus-cli`, `mergus-py` and `mergus-testkit` enable the feature
//! (MG-REQ-0126.5); they create these values and pass them to the crates that need them.

mod clock;
mod confinement;
mod database;
mod environment;
mod file_system;
mod keychain;
mod network;
mod process;
mod python;
mod python_installer;
mod python_pins;
mod random;
#[cfg(test)]
#[path = "../../tests/scratch/mod.rs"]
mod scratch;
#[cfg(test)]
mod scratch_tests;
mod spawn;
mod sql_parser;
mod uv_archive;

pub use clock::RealClock;
pub use database::RealDatabase;
pub use environment::RealEnvironment;
pub use file_system::RealFileSystem;
pub use keychain::RealKeychain;
pub use network::RealNetwork;
pub use process::RealProcess;
pub use python::{PYTHON_TIMEOUT, RealPython};
pub use python_installer::RealPythonInstaller;
pub use random::RealRandom;
pub use spawn::RealSpawner;
pub use sql_parser::RealSqlParser;
