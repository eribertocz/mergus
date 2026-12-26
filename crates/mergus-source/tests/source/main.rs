//! The integration tests of `mergus-source`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod brake;
mod care;
mod catalog;
mod changes;
mod checks;
mod compare;
mod engine;
mod excel;
mod extract;
mod file_forms;
mod file_read;
mod files;
mod folder;
mod incremental;
mod marks_and_deletes;
mod newer;
mod null_keys;
mod pii_checks;
mod raw_names;
mod raw_options;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
#[cfg(test)]
mod scripted;
