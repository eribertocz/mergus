//! What Mergus keeps on this computer for its user, outside the project (MG-REQ-0540): its cache
//! folder, the work of each project and the store of each `dev-*` environment.

use std::path::{Path, PathBuf};

use mergus_contracts::hash::sha256_hex;

use super::Configuration;
use super::warehouse::MERGUS;

/// The length of the name a project has in the cache folder.
const KEY: usize = 16;

impl Configuration {
    /// The cache folder of the project at `root` (MG-REQ-0540.1): `[cache] location`, or `mergus/`
    /// in `user`, the cache directory of the user; `None` without either.
    #[must_use]
    pub fn cache(&self, root: &Path, user: Option<&Path>) -> Option<PathBuf> {
        let cache = self.project.value.get("cache");
        let location = cache.and_then(|cache| cache.get("location")?.as_str());
        match location.filter(|location| !location.is_empty()) {
            Some(location) => Some(root.join(location)),
            None => Some(user?.join(MERGUS)),
        }
    }
}

/// The work folder, in the cache folder `cache`, of the project at `root` (MG-REQ-0540).
#[must_use]
pub fn work_folder(cache: &Path, root: &Path) -> PathBuf {
    cache.join("work").join(key(root))
}

/// The folder, in the cache folder `cache`, of the store of the `dev-*` environment `name` of the
/// project at `root` (MG-REQ-1205.1).
#[must_use]
pub fn dev_folder(cache: &Path, root: &Path, name: &str) -> PathBuf {
    cache.join("dev").join(key(root)).join(name)
}

/// The name of the project at `root` in the cache folder: the first characters of the SHA-256 of
/// its absolute path.
fn key(root: &Path) -> String {
    let mut hash = sha256_hex(root.as_os_str().as_encoded_bytes());
    hash.truncate(KEY);
    hash
}
