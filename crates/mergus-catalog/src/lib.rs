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

#![forbid(unsafe_code)]

mod chain;
mod encode;
mod error;
mod id;
mod layout;
mod location;
mod store;

pub use chain::{ChainError, Sealed, manifest_hash, seal, verify_chain};
pub use encode::encode;
pub use error::CatalogError;
pub use id::ManifestId;
pub use layout::{DocumentId, DocumentKind};
pub use location::{LocationError, check_location};
pub use store::CatalogStore;
