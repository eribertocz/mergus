//! The integration tests of `mergus-ports`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

use mergus_contracts::{Text, Value};
use mergus_ports::PortError;

mod account;
mod defaults;
mod failures;
mod moved;
mod once;
mod python;
mod python_child;
#[cfg(test)]
#[path = "../scratch/mod.rs"]
mod scratch;
mod sql_parser;
mod sql_text;
mod stores;
mod streaming;

/// What a person reads of `error`, whose text the message files of a higher layer hold.
#[cfg(test)]
fn said(error: &PortError) -> String {
    error.text::<Text, Value>().to_string()
}
