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
//! the pointer `envs/<environment>/latest` by compare-and-swap (MG-REQ-0248). The members of
//! a table entry come from [`data_token`] (MG-REQ-0251) and [`freshness`] (MG-REQ-0259), and
//! `readable_until` from [`readable_until`] (MG-REQ-0255).
//!
//! [`pin`] turns the recipe of a storage adapter into the `pin` of a table entry
//! (MG-REQ-0249), [`ducklake_catalogs`] gives `catalogs[]`, one snapshot per DuckLake catalog,
//! and [`check_catalogs`] refuses a manifest whose tables are not all pinned at their
//! catalog's snapshot (MG-REQ-0258); [`seal`] runs it. [`pinned_tables`] reads how to read
//! every table from the manifest alone, and [`CatalogStore::read_pinned`] reads one pinned
//! version, failing with [`ReadError`] when it expired or never existed (MG-REQ-0252).

#![forbid(unsafe_code)]

mod chain;
mod encode;
mod error;
mod freshness;
mod id;
mod layout;
mod location;
mod pin;
mod pointer;
mod read;
mod store;
mod time;
mod token;

pub use chain::{ChainError, Sealed, manifest_hash, seal, verify_chain};
pub use encode::encode;
pub use error::CatalogError;
pub use freshness::{FreshnessError, TableFreshness, freshness};
pub use id::ManifestId;
pub use layout::{DocumentId, DocumentKind};
pub use location::{LocationError, check_location};
pub use pin::{PinError, PinnedTable, check_catalogs, ducklake_catalogs, pin, pinned_tables};
pub use pointer::Publication;
pub use read::ReadError;
pub use store::CatalogStore;
pub use time::{DEFAULT_ROLLBACK_WINDOW, readable_until, rfc3339};
pub use token::{TableData, TokenError, data_token};
