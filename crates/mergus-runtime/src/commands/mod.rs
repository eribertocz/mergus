//! What each command does, behind [`crate::perform`].

pub(crate) mod asked;
pub(crate) mod audit;
pub(crate) mod audit_at;
pub(crate) mod backup;
pub(crate) mod catalog;
pub(crate) mod cli_schema;
pub(crate) mod confirm;
pub(crate) mod cycle;
pub(crate) mod dev;
pub(crate) mod diagnostic;
pub(crate) mod diff;
pub(crate) mod doctor;
pub(crate) mod environment;
pub(crate) mod error;
pub(crate) mod exit;
pub(crate) mod explain;
pub(crate) mod files;
pub(crate) mod fmt;
pub(crate) mod force_schema;
pub(crate) mod freshness;
pub(crate) mod halt;
pub(crate) mod idempotency;
pub(crate) mod init;
pub(crate) mod lease;
pub(crate) mod limits;
pub(crate) mod lineage;
pub(crate) mod ls;
pub(crate) mod metrics;
pub(crate) mod migrate;
pub(crate) mod models;
pub(crate) mod name;
pub(crate) mod ops;
pub(crate) mod output;
pub(crate) mod plan;
pub(crate) mod ports;
pub(crate) mod preview;
pub(crate) mod project;
pub(crate) mod promote;
pub(crate) mod python;
pub(crate) mod rollback;
pub(crate) mod run;
pub(crate) mod run_id;
pub(crate) mod run_status;
pub(crate) mod scaffold;
pub(crate) mod schedule;
pub(crate) mod secret;
pub(crate) mod settings;
pub(crate) mod status;
pub(crate) mod trace;
pub(crate) mod ui;
pub(crate) mod validate;
pub(crate) mod why;

pub(crate) use mergus_command::{args, table};

#[cfg(test)]
mod tests;
