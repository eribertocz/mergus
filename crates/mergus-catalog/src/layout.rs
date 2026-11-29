//! Where each document is stored under the catalog root (MG-REQ-0245.2).

use crate::encode::encode;
use crate::id::ManifestId;

/// The directory of the manifests under the catalog root.
const MANIFESTS: &str = "manifests";

/// The identifier of a catalog document (MG-REQ-0211): the origin of the catalog and its
/// snapshot.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocumentId {
    /// The origin of the catalog, such as `ducklake:prod`.
    pub origin: String,
    /// The snapshot of the catalog.
    pub snapshot: String,
}

/// The two kinds of catalog document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocumentKind {
    /// A `catalog_schema` document, stored under `schema/`.
    Schema,
    /// A `catalog_state` document, stored under `state/`.
    State,
}

impl DocumentKind {
    fn directory(self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::State => "state",
        }
    }
}

/// The parts of the path of a document under the catalog root:
/// `<encoded origin>/schema|state/<encoded snapshot>.json`.
pub(crate) fn document(kind: DocumentKind, id: &DocumentId) -> [String; 3] {
    [
        encode(&id.origin),
        kind.directory().to_owned(),
        format!("{}.json", encode(&id.snapshot)),
    ]
}

/// The parts of the path of a manifest under the catalog root:
/// `manifests/<manifest_id>.json`.
pub(crate) fn manifest(id: &ManifestId) -> [String; 2] {
    [MANIFESTS.to_owned(), format!("{}.json", id.as_str())]
}
