//! The integration tests of `mergus-cli`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod check_tables;
mod child_programs;
mod containers;
mod corpus;
mod demo_run;
mod dev_raw_run;
mod first_steps_run;
mod freshness_run;
mod held_run;
mod installer;
#[cfg(target_os = "linux")]
mod interrupted_load;
mod limits_run;
mod load_report_run;
mod macros_run;
mod managed_python;
mod moved_store;
mod new_rows_kinds;
mod new_rows_run;
mod no_metrics;
mod numbered_run;
mod parameters_run;
mod pii_gate_run;
mod polars_inputs_run;
mod polars_only_run;
mod polars_plan_run;
mod polars_run;
mod port_failures;
mod preview_run;
mod properties;
mod properties_values;
mod raw_off_run;
mod released_state;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod secret_arguments_run;
mod secret_run;
mod slt;
mod snapshots;
mod standard_values;
mod state;
mod stored_run;
#[cfg(test)]
mod support;
#[cfg(target_os = "linux")]
mod terminal_run;
mod true_runs;
mod types_run;
mod ui_run;
mod upstream_run;
mod value_run;
mod zones_run;
