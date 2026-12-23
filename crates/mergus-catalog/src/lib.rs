//! Catalog documents, manifests, pointer compare-and-swap.
//!
//! [`CatalogStore`] stores the catalog documents (`schema` and `state`) and the manifests of
//! an environment under the catalog root `<gold location>/catalog/` (MG-REQ-0245.1), each at
//! the path its identifier gives (MG-REQ-0245.2, [`encode`]). A document is written once,
//! atomically (MG-REQ-0246), never overwritten (MG-REQ-0245) and never deleted: the store has
//! no operation that removes one (MG-REQ-0257).
//!
//! [`seal`] gives a manifest its `previous_hash` and `hash`, and its file bytes as canonical
//! JSON (MG-REQ-0250); [`verify_chain`] checks the chain of manifests that ends at a given
//! one. [`ManifestId`] is the identifier of a manifest (MG-REQ-0253.5), and
//! [`check_location`] refuses a table location that carries a credential (MG-REQ-0254).
//!
//! [`CatalogStore::publish`] writes a [`Publication`] in the order of MG-REQ-0247 and moves
//! the pointer `envs/<environment>/latest` by compare-and-swap (MG-REQ-0248). A run writes its
//! [`Pending`] record under `envs/<environment>/pending/` before its data commit
//! (MG-REQ-0902.2). [`CatalogStore::roll_back`] writes the marker
//! `envs/<environment>/withdrawn/<manifest_id>.json` of each manifest a [`Rollback`] withdraws
//! before it moves the pointer (MG-REQ-0256), and [`CatalogStore::manifests`] lists every
//! manifest of an environment with its marker, [`StoredManifest`];
//! [`CatalogStore::manifest_at`] finds the one its pointer named at an instant,
//! [`ManifestAt`] (MG-REQ-1123.2). The
//! members of
//! a table entry come from [`data_token`] (MG-REQ-0251) and [`freshness`] (MG-REQ-0259), and
//! `readable_until` from [`readable_until`] (MG-REQ-0255).
//!
//! [`pin`] turns the recipe of a storage adapter into the `pin` of a table entry
//! (MG-REQ-0249), [`ducklake_catalogs`] gives `catalogs[]`, one snapshot per DuckLake catalog,
//! and [`check_catalogs`] refuses a manifest whose tables are not all pinned at their
//! catalog's snapshot (MG-REQ-0258); [`seal`] runs it. [`pinned_tables`] reads how to read
//! every table from the manifest alone, and [`CatalogStore::read_pinned`] reads one pinned
//! version, failing with [`ReadError`] when it expired or never existed (MG-REQ-0252).
//!
//! [`catalog_schema`] and [`catalog_state`] build the two documents Menura reads: their
//! [`document_id`] (MG-REQ-0211), the [`logical_type`] of each column (MG-REQ-0215) and its
//! nullability (MG-REQ-0216), the [`period_tokens`] of partitioned relations (MG-REQ-0213) and
//! the version of each relation from the manifest's data tokens (MG-REQ-0218), live relations
//! omitted; [`add_checks`] lists the integrity checks that ran, a check that could not run
//! omitted (MG-REQ-0235). [`check_data_token`] and [`check_live_relations`] check them before publication
//! (MG-REQ-0218.2, MG-REQ-0219); [`copy_hash`] copies a hash from Menura's documents
//! (MG-REQ-0214). [`check_document`] checks either document against the vendored JSON Schema
//! of the pinned Menura release that its `contract` and `contract_version` select
//! (MG-REQ-0210.1); [`check_state_rules`] checks the CAT-8 rules of a `catalog_state` against the
//! `catalog_schema` it names (MG-REQ-0210.3).
//!
//! The state version, [`STATE_VERSION`], is carried by a file [`STATE_FILE`] at the catalog
//! root and in `.mergus/`, and by each pending record (MG-REQ-1541.1);
//! [`CatalogStore::check_state`] checks the catalog root and [`CatalogStore::migration`]
//! gives the files that bring it to this version (MG-REQ-1552).

#![forbid(unsafe_code)]

mod chain;
mod encode;
mod error;
mod freshness;
mod history;
mod id;
mod layout;
mod lease;
mod location;
mod menura;
mod pending;
mod pin;
mod pointer;
mod read;
mod state_version;
mod store;
mod time;
mod token;
mod withdrawn;

pub use chain::{ChainError, Sealed, manifest_hash, seal, verify_chain};
pub use encode::encode;
pub use error::CatalogError;
pub use freshness::{FreshnessError, TableFreshness, freshness, stale_at};
pub use history::{ManifestAt, StoredManifest};
pub use id::ManifestId;
pub use layout::{DocumentId, DocumentKind};
pub use lease::{Lease, LeaseFound, LeaseVersion};
pub use location::{LocationError, check_location};
pub use menura::{
    AGGREGATE_TIME_ZONE, AggregateBuild, add_aggregate_builds, aggregate_build, aggregate_builds,
    build_definition, check_live_relations_withdrawn, partition_versions,
};
pub use menura::{
    CatalogSchema, CheckState, DocumentError, EngineVersion, Grain, LogicalType, Partitioning,
    PeriodRows, PeriodVersion, SchemaColumn, SchemaRelation, TimePrecision, UnsupportedType,
    add_checks, catalog_schema, catalog_state, check_data_token, check_document,
    check_live_relations, check_state_rules, copy_hash, document_id, logical_type, period_tokens,
};
pub use pending::Pending;
pub use pin::{PinError, PinnedTable, check_catalogs, ducklake_catalogs, pin, pinned_tables};
pub use pointer::Publication;
pub use read::ReadError;
pub use state_version::{
    Rewrite, STATE_FILE, STATE_VERSION, StateFound, check_version, create_marker, marker,
    parse_marker, read_marker, write_marker,
};
pub use store::CatalogStore;
pub use time::{DEFAULT_ROLLBACK_WINDOW, parse_rfc3339, readable_until, rfc3339};
pub use token::{TableData, TokenError, data_token};
pub use withdrawn::{Rollback, Withdrawal};
