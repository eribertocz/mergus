//! The integration tests of `mergus-project`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod check_tables;
mod config;
mod cycles;
mod environments;
mod file_tables;
mod folder;
mod identifiers;
mod layout;
mod limits;
mod models;
mod names;
mod ops_retention;
mod ops_sample;
mod parameters;
#[cfg(test)]
mod partitions;
mod properties;
mod python;
mod python_interpreter;
mod read;
mod references;
mod reuse;
mod schedule;
mod secrets;
mod sources;
mod sql;
mod standard_values;
#[cfg(test)]
mod steps;
#[cfg(test)]
mod stores;
mod strict_integrity;
