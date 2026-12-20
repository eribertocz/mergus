//! Where each document is stored under the catalog root (MG-REQ-0245.2).

pub use mergus_contracts::generated::mergus_manifest_v1::DocumentId;

use crate::encode::encode;
use crate::id::ManifestId;

/// The directory of the manifests under the catalog root.
const MANIFESTS: &str = "manifests";

/// The directory of the environment pointers under the catalog root.
const ENVIRONMENTS: &str = "envs";

/// The file name of the pointer of an environment.
const LATEST: &str = "latest";

/// The directory of the pending records of an environment (MG-REQ-0902.2).
const PENDING: &str = "pending";

/// The directory of the withdrawn markers of an environment (MG-REQ-0256).
const WITHDRAWN: &str = "withdrawn";

/// The parts of the marker of the state version under the catalog root: `state_version`
/// (MG-REQ-1541.1).
pub(crate) fn state_version() -> [String; 1] {
    [crate::state_version::STATE_FILE.to_owned()]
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

/// The parts of the directory of the manifests under the catalog root: `manifests`.
pub(crate) fn manifests() -> [String; 1] {
    [MANIFESTS.to_owned()]
}

/// The parts of the path of a manifest under the catalog root:
/// `manifests/<manifest_id>.json`.
pub(crate) fn manifest(id: &ManifestId) -> [String; 2] {
    [MANIFESTS.to_owned(), format!("{}.json", id.as_str())]
}

/// The parts of the directory of the pointer of `environment` under the catalog root:
/// `envs/<encoded environment>`.
pub(crate) fn environment(environment: &str) -> [String; 2] {
    [ENVIRONMENTS.to_owned(), encode(environment)]
}

/// The file name of the pointer in the directory of its environment.
pub(crate) const fn latest() -> &'static str {
    LATEST
}

/// The parts of the directory of the pending records of `environment` under the catalog
/// root: `envs/<encoded environment>/pending`.
pub(crate) fn pending(environment: &str) -> [String; 3] {
    let [envs, name] = self::environment(environment);
    [envs, name, PENDING.to_owned()]
}

/// The parts of the withdrawn marker of the manifest `id` in `environment` under the catalog
/// root: `envs/<encoded environment>/withdrawn/<manifest_id>.json`.
pub(crate) fn withdrawn(environment: &str, id: &ManifestId) -> [String; 4] {
    let [envs, name] = self::environment(environment);
    [
        envs,
        name,
        WITHDRAWN.to_owned(),
        format!("{}.json", id.as_str()),
    ]
}
