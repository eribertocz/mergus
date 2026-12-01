//! Every name Mergus uses from another module, defined once (MG-REQ-0207).
//!
//! Code never spells these names as literals: it uses these constants. The names of the
//! contracts Mergus owns are the `NAME` constants of the generated types
//! ([`crate::Contract::NAME`]).

/// The name of the Mergus binary.
pub const BINARY: &str = "mergus";

/// The Menura contract that describes the catalog schema; Mergus produces it.
pub const MENURA_CATALOG_SCHEMA: &str = "catalog_schema";

/// The Menura contract that describes the catalog state; Mergus produces it.
pub const MENURA_CATALOG_STATE: &str = "catalog_state";

/// The Menura contract that states what a producer must provide; Mergus consumes it.
pub const MENURA_PRODUCER_REQUIREMENTS: &str = "producer_requirements";

/// The Menura contract that lists the integrity checks; Mergus reads it (MG-REQ-0217.1).
pub const MENURA_INTEGRITY_CHECKS: &str = "menura.integrity_checks";

/// The Menura contract of the validation report; Mergus reads it (MG-REQ-0217.1).
pub const MENURA_VALIDATION_REPORT: &str = "menura.validation_report";

/// The Menura contract of the migration report, whose producer gives Menura's version; Mergus
/// reads it (MG-REQ-0217.1, MG-REQ-0299.4).
pub const MENURA_MIGRATION_REPORT: &str = "menura.migration_report";

/// The one Menura release Mergus is pinned to (MG-REQ-0299.1).
pub const MENURA_VERSION: &str = "1.2.0";

/// The name of the Menura program, found on `PATH` (MG-REQ-0299.1, MG-REQ-0299.3).
pub const MENURA_PROGRAM: &str = "menura";
