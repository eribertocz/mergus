//! What a program can know of the disk that holds a folder (MG-REQ-0528, MG-REQ-0543.4).

/// The disk that holds a path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Disk {
    /// The kind of its file system when it is one of the network, such as `nfs4`.
    pub network: Option<String>,
    /// Whether the disk is encrypted; `None` when it cannot be told.
    pub encrypted: Option<bool>,
}
