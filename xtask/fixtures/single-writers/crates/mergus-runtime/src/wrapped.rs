//! An `impl` that rustfmt wrapped onto two lines.

/// Storage written outside the adapter crates, with a long name.
pub struct DirectStorageWithAVeryLongNameThatWraps;

impl mergus_adapter::StorageAdapter
    for DirectStorageWithAVeryLongNameThatWraps
{
}
