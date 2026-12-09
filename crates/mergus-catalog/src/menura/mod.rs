//! The two documents Mergus produces for Menura, `catalog_schema` and `catalog_state`.

mod aggregate;
mod checks;
mod conform;
mod error;
mod live;
mod rules;
mod schema;
mod state;
mod types;

pub use aggregate::{
    AGGREGATE_TIME_ZONE, AggregateBuild, add_aggregate_builds, aggregate_build, aggregate_builds,
    build_definition, partition_versions,
};
pub use checks::{CheckState, add_checks};
pub use conform::check_document;
pub use error::DocumentError;
pub use live::{check_live_relations, check_live_relations_withdrawn};
pub use rules::check_state_rules;
pub use schema::{
    CatalogSchema, EngineVersion, SchemaColumn, SchemaRelation, UnsupportedType, catalog_schema,
    copy_hash, document_id,
};
pub use state::{
    Grain, Partitioning, PeriodRows, PeriodVersion, catalog_state, check_data_token, period_tokens,
};
pub use types::{LogicalType, TimePrecision, logical_type};
