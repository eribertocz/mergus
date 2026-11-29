//! Fixture crate `mergus-ops`: it moves the pointer itself.

/// The pointer of an environment, under the catalog root `root`, named outside
/// `mergus-catalog`.
pub fn pointer(root: &std::path::Path) -> std::path::PathBuf {
    root.join("envs").join("prod").join("latest")
}
