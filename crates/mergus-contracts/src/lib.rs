//! Rust types generated from `schemas/`.
//!
//! Every contract Mergus owns has a JSON Schema in `schemas/` (MG-REQ-0201). Its Rust types
//! are generated into [`generated`] by `cargo xtask contracts-generate`, and
//! `cargo xtask contracts-generated` fails when they are out of date (MG-REQ-0202). A
//! document becomes a [`ValidDocument`], the only form that may be written or printed, by
//! passing [`validate`] (MG-REQ-0203). [`names`] holds every name Mergus uses from another
//! module (MG-REQ-0207).
//!
//! [`validate_event`] also checks the fields each type of `mergus_events` requires
//! (MG-REQ-0295).
//!
//! [`validate_manifest`] also checks the formats of `mergus_manifest` and the members of each
//! `pin` (MG-REQ-0253.8), and the order of the `pii` member of each table (MG-REQ-1037.1).
//!
//! [`MANIFEST_POINTER_SCHEMA`] is the schema of the pointer `envs/<environment>/latest` of
//! `mergus_manifest` (MG-REQ-0253.4).
//!
//! [`read`] reads a document of any minor version of a known major version (MG-REQ-0206).
//! A document is hashed or signed only as its canonical JSON (RFC 8785):
//! [`ValidDocument::hash_input`] and [`canonical_json`] give it (MG-REQ-0208).
//!
//! [`check_against`] is the only check of a document against a schema of `schemas/`
//! (MG-REQ-0155), and [`time`] the only place that computes civil time (MG-REQ-0154).
//!
//! [`hash`] holds SHA-256, the only hash Mergus uses (MG-REQ-0186).
//!
//! [`TraceId`] is the W3C trace a request or a command belongs to (MG-REQ-1458).
//!
//! [`Diagnostic`] is one error or warning a command found (MG-REQ-1324).
//!
//! [`Text`] is what a person reads, a key of the message files of `locales/` (MG-REQ-1318).
//!
//! The crate is pure: it performs no I/O (MG-REQ-0004).

#![forbid(unsafe_code)]

mod canonical;
mod diagnostic;
mod emit;
mod events;
pub mod generated;
pub mod hash;
mod manifest_pii;
pub mod names;
mod read;
mod schema;
#[macro_use]
mod text;
pub mod time;
mod trace;
mod validate;

pub use canonical::canonical_json;
pub use diagnostic::{Diagnostic, Location};
pub use emit::{Contract, ContractSchema, EmitError, ValidDocument, validate};
pub use events::{required_fields, validate_event};
pub use read::{ReadError, read};
pub use schema::{KEYWORDS, Schema, SchemaError};
pub use text::{Language, Recorded, Text, Told, Untold, Value};
pub use trace::TraceId;
pub use validate::{Violation, check_against, validate_manifest};

/// The JSON Schema of the pointer `envs/<environment>/latest`, a document
/// {`manifest_id`, `moved_at`} that names the manifest an environment publishes
/// (MG-REQ-0253.4). Its formats are those of MG-REQ-0253.8, checked in code.
pub const MANIFEST_POINTER_SCHEMA: &str =
    include_str!("../../../schemas/mergus_manifest/v1/latest.schema.json");
