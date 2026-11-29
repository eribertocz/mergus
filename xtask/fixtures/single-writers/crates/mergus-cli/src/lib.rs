//! Fixture crate `mergus-cli`: it writes catalog documents itself.

/// The root of the catalog documents, named outside `mergus-catalog`.
pub fn catalog_root(gold: &std::path::Path) -> std::path::PathBuf {
    gold.join("catalog/")
}
