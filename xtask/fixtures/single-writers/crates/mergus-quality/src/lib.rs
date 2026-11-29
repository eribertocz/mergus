//! Fixture crate `mergus-quality`: it joins the catalog root itself.

/// The catalog root of the gold location `gold`, named outside `mergus-catalog`.
pub fn catalog_root(gold: &std::path::Path) -> std::path::PathBuf {
    gold.join("catalog")
}

/// A configuration key named `catalog` is not a location.
pub const KEY: &str = "catalog";
