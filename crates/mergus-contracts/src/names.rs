//! Every name Mergus uses from another module, defined once (MG-REQ-0207).
//!
//! Code never spells these names as literals: it uses these constants. The names of the
//! contracts Mergus owns are the `NAME` constants of the generated types
//! ([`crate::Contract::NAME`]).

/// The name of the Mergus binary.
pub const BINARY: &str = "mergus";

/// The Menura contract that describes the catalog schema; Mergus produces it
/// (MG-REQ-0217.1).
pub const MENURA_CATALOG_SCHEMA: &str = "menura.catalog_schema";

/// The Menura contract that describes the catalog state; Mergus produces it (MG-REQ-0217.1).
pub const MENURA_CATALOG_STATE: &str = "menura.catalog_state";

/// The Menura contract that lists the integrity checks; Mergus reads it (MG-REQ-0217.1).
pub const MENURA_INTEGRITY_CHECKS: &str = "menura.integrity_checks";

/// The Menura contract of the validation report; Mergus reads it (MG-REQ-0217.1).
pub const MENURA_VALIDATION_REPORT: &str = "menura.validation_report";

/// The Menura contract of the migration report, whose producer gives Menura's version; Mergus
/// reads it (MG-REQ-0217.1, MG-REQ-0299.4).
pub const MENURA_MIGRATION_REPORT: &str = "menura.migration_report";

/// The one Menura release Mergus is pinned to (MG-REQ-0299.1).
pub const MENURA_VERSION: &str = "1.3.0";

/// The name of the Menura program, found on `PATH` (MG-REQ-0299.1, MG-REQ-0299.3).
pub const MENURA_PROGRAM: &str = "menura";

/// The contract version of the `catalog_schema` documents Mergus produces for the pinned
/// release, as Menura's specification gives it (CAT-2.1 of Menura 1.3.0).
pub const MENURA_CATALOG_SCHEMA_VERSION: &str = "1.1.0";

/// The contract version of the `catalog_state` documents Mergus produces for the pinned
/// release, as Menura's specification gives it (CAT-2.1 of Menura 1.3.0).
pub const MENURA_CATALOG_STATE_VERSION: &str = "1.2.0";

/// The field and value names of Menura's `catalog_schema` and `catalog_state` documents, and
/// of the members Mergus copies from Menura's other documents.
pub mod catalog {
    /// `contract`.
    pub const CONTRACT: &str = "contract";
    /// `contract_version`.
    pub const CONTRACT_VERSION: &str = "contract_version";
    /// `document_id`.
    pub const DOCUMENT_ID: &str = "document_id";
    /// `schema_document_id`.
    pub const SCHEMA_DOCUMENT_ID: &str = "schema_document_id";
    /// `origin`, of a token.
    pub const ORIGIN: &str = "origin";
    /// `snapshot`, of a token.
    pub const SNAPSHOT: &str = "snapshot";
    /// `engine`, of a schema document.
    pub const ENGINE: &str = "engine";
    /// `name`, of an engine or a column.
    pub const NAME: &str = "name";
    /// `version`, of an engine, a relation or a period.
    pub const VERSION: &str = "version";
    /// `relations`.
    pub const RELATIONS: &str = "relations";
    /// `source`, of a relation.
    pub const SOURCE: &str = "source";
    /// `columns`, of a relation.
    pub const COLUMNS: &str = "columns";
    /// `logical_type`, of a column.
    pub const LOGICAL_TYPE: &str = "logical_type";
    /// `physical_type`, of a column.
    pub const PHYSICAL_TYPE: &str = "physical_type";
    /// `nullable`, of a column.
    pub const NULLABLE: &str = "nullable";
    /// `kind`, of a logical type.
    pub const KIND: &str = "kind";
    /// `bits`, of an integer or float type.
    pub const BITS: &str = "bits";
    /// `signed`, of an integer type.
    pub const SIGNED: &str = "signed";
    /// `precision`, of a decimal or timestamp type.
    pub const PRECISION: &str = "precision";
    /// `scale`, of a decimal type.
    pub const SCALE: &str = "scale";
    /// `with_time_zone`, of a timestamp type.
    pub const WITH_TIME_ZONE: &str = "with_time_zone";
    /// `element`, of a list type.
    pub const ELEMENT: &str = "element";
    /// `row_count_estimate`, of a relation state.
    pub const ROW_COUNT_ESTIMATE: &str = "row_count_estimate";
    /// `partitions`, of a relation state.
    pub const PARTITIONS: &str = "partitions";
    /// `column`, of partitions.
    pub const COLUMN: &str = "column";
    /// `grain`, of partitions.
    pub const GRAIN: &str = "grain";
    /// `versions`, of partitions.
    pub const VERSIONS: &str = "versions";
    /// `period`, of a period version.
    pub const PERIOD: &str = "period";
    /// `model_hash`, which Mergus copies from `integrity_checks` (MG-REQ-0214).
    pub const MODEL_HASH: &str = "model_hash";
    /// `definition_hash`, which Mergus copies from Menura's documents (MG-REQ-0214).
    pub const DEFINITION_HASH: &str = "definition_hash";

    /// The kinds of logical type.
    pub mod kind {
        /// `boolean`.
        pub const BOOLEAN: &str = "boolean";
        /// `text`.
        pub const TEXT: &str = "text";
        /// `date`.
        pub const DATE: &str = "date";
        /// `time`.
        pub const TIME: &str = "time";
        /// `interval`.
        pub const INTERVAL: &str = "interval";
        /// `binary`.
        pub const BINARY: &str = "binary";
        /// `uuid`.
        pub const UUID: &str = "uuid";
        /// `unsupported`.
        pub const UNSUPPORTED: &str = "unsupported";
        /// `integer`.
        pub const INTEGER: &str = "integer";
        /// `decimal`.
        pub const DECIMAL: &str = "decimal";
        /// `float`.
        pub const FLOAT: &str = "float";
        /// `timestamp`.
        pub const TIMESTAMP: &str = "timestamp";
        /// `list`.
        pub const LIST: &str = "list";
    }

    /// The precisions of a timestamp type.
    pub mod precision {
        /// Seconds.
        pub const S: &str = "s";
        /// Milliseconds.
        pub const MS: &str = "ms";
        /// Microseconds.
        pub const US: &str = "us";
        /// Nanoseconds.
        pub const NS: &str = "ns";
    }

    /// The grains of partitions.
    pub mod grain {
        /// `day`.
        pub const DAY: &str = "day";
        /// `week`.
        pub const WEEK: &str = "week";
        /// `month`.
        pub const MONTH: &str = "month";
        /// `quarter`.
        pub const QUARTER: &str = "quarter";
        /// `year`.
        pub const YEAR: &str = "year";
    }
}
