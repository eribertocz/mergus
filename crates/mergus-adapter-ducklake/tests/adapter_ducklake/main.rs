//! The integration tests of `mergus-adapter-ducklake`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

#[cfg(test)]
mod computed;
mod ducklake;
mod file_sizes;
mod intermediate;
mod latest;
#[cfg(test)]
mod named;
mod nested;
mod real;
mod restore;
mod row_forms;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod stores;
mod streaming;
#[cfg(test)]
mod transaction;
#[cfg(test)]
mod versions;
