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
pub const MENURA_VERSION: &str = "1.7.0";

/// Where the releases of Menura are, with the archives of [`MENURA_ARCHIVES`] (MG-REQ-0221.3).
pub const MENURA_REPOSITORY: &str = "https://github.com/eribertocz/menura";

/// The archive of the release [`MENURA_VERSION`] of each platform: the system and the processor,
/// as `std::env::consts` names them, the name of the file and its SHA-256, taken from
/// `menura-1.7.0-sha256sums.txt`, whose signature was verified (MG-REQ-0221.3).
pub const MENURA_ARCHIVES: [(&str, &str, &str, &str); 5] = [
    (
        "linux",
        "x86_64",
        "menura-1.7.0-linux-x86-64.tar.gz",
        "5a7f23c82025eee03772ac951e2ebb9886efbef5dfd5a71cbbaf6b1f406c8c29",
    ),
    (
        "linux",
        "aarch64",
        "menura-1.7.0-linux-arm64.tar.gz",
        "68afd66b35ce07e95f3ed051d9924bccff70d61a62827fb64c0fb59698b7337a",
    ),
    (
        "macos",
        "x86_64",
        "menura-1.7.0-macos-x86-64.tar.gz",
        "dcfc7152617085a24733482d12742c03b0ba5b50f5d614e25cdb9007172e62f2",
    ),
    (
        "macos",
        "aarch64",
        "menura-1.7.0-macos-arm64.tar.gz",
        "d6a522f7c6f33f702dcce430fe67e1111646143bceccab2351f6808ef0089069",
    ),
    (
        "windows",
        "x86_64",
        "menura-1.7.0-windows-x86-64.zip",
        "89e280aabb49258c0782d8f7260288f08179a88e48134db041cd5b764cb8b51b",
    ),
];

/// The name of the Menura program, found as MG-REQ-0221 says (MG-REQ-0299.1).
pub const MENURA_PROGRAM: &str = "menura";

/// The contract version of the `catalog_schema` documents Mergus produces for the pinned
/// release, as Menura's specification gives it (CAT-2.1 of Menura 1.7.0).
pub const MENURA_CATALOG_SCHEMA_VERSION: &str = "1.1.0";

/// The contract version of the `catalog_state` documents Mergus produces for the pinned
/// release, as Menura's specification gives it (CAT-2.1 of Menura 1.7.0).
pub const MENURA_CATALOG_STATE_VERSION: &str = "1.2.0";

/// The version of the state this binary reads and writes (MG-REQ-1541): state of any other
/// version is refused, never migrated (MG-REQ-1546.2).
pub const STATE_VERSION: u32 = 2;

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
