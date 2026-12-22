//! The integration tests of `mergus-cli`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod demo_run;
mod held_run;
mod installer;
mod limits_run;
mod load_report_run;
mod managed_python;
mod numbered_run;
mod pii_gate_run;
mod polars_run;
mod raw_off_run;
mod released_state;
mod secret_run;
mod state;
#[cfg(test)]
mod support;
