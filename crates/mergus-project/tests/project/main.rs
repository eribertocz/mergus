//! The integration tests of `mergus-project`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod config;
mod cycles;
mod declared;
mod environments;
mod file_tables;
mod folder;
mod identifiers;
#[cfg(test)]
mod kept;
mod layout;
mod limits;
mod names;
mod ops_retention;
mod ops_sample;
mod partitions;
mod pauta;
mod properties;
mod python;
mod python_interpreter;
mod readers;
mod references;
mod reuse;
mod schedule;
mod schedule_loads;
mod secrets;
mod sources;
mod standard_values;
mod steps;
#[cfg(test)]
mod stores;
mod strict_integrity;
mod whole;
