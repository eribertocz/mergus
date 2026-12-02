//! The two documents Mergus produces for Menura, `catalog_schema` and `catalog_state`.

mod checks;
mod error;
mod live;
mod schema;
mod state;
mod types;

pub use checks::{CheckState, add_checks};
pub use error::DocumentError;
pub use live::check_live_relations;
pub use schema::{
    CatalogSchema, EngineVersion, SchemaColumn, SchemaRelation, UnsupportedType, catalog_schema,
    copy_hash, document_id,
};
pub use state::{
    Grain, Partitioning, PeriodRows, PeriodVersion, catalog_state, check_data_token, period_tokens,
};
pub use types::{LogicalType, TimePrecision, logical_type};
