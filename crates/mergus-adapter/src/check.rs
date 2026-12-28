//! The capability check of MG-REQ-0287.

use mergus_contracts::{Text, Told, displayed, text};

use arrow::datatypes::DataType;

use crate::{Capabilities, CapabilityError, Versioning, WriteMode};

/// One write mode or feature a run needs from its adapter.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Requirement {
    /// The write mode is implemented.
    WriteMode(WriteMode),
    /// Data versions are kept, natively or by files.
    Versioning,
    /// One commit can span several tables.
    MultiTableTransactions,
    /// Several clients can write at the same time.
    ConcurrentClients,
    /// The Arrow type is stored exactly.
    ExactType(DataType),
}

impl Requirement {
    /// Returns whether `capabilities` declares this requirement.
    fn is_declared(&self, capabilities: &Capabilities) -> bool {
        match self {
            Self::WriteMode(mode) => capabilities.write_modes.contains(mode),
            Self::Versioning => capabilities.versioning != Versioning::None,
            Self::MultiTableTransactions => capabilities.multi_table_transactions,
            Self::ConcurrentClients => capabilities.concurrent_clients,
            Self::ExactType(data_type) => capabilities.exact_types.contains(data_type),
        }
    }
}

impl Told for Requirement {
    fn text(&self) -> Text {
        match self {
            Self::WriteMode(mode) => text!("adapter-write-mode", mode = mode.to_string()),
            Self::Versioning => text!("adapter-versioning"),
            Self::MultiTableTransactions => text!("adapter-transactions"),
            Self::ConcurrentClients => text!("adapter-clients"),
            Self::ExactType(data_type) => {
                text!("adapter-exact-type", data_type = data_type.to_string())
            }
        }
    }
}

displayed!(Requirement);

/// Checks `needs` against what an adapter declares, from its declaration only, so a caller
/// runs it before any data is extracted (MG-REQ-0287).
///
/// # Errors
///
/// Returns a [`CapabilityError`] naming every requirement not declared, in the order of
/// `needs`.
///
/// ```
/// use mergus_adapter::{Capabilities, Requirement, WriteMode, check_capabilities};
///
/// let declared = Capabilities {
///     write_modes: vec![WriteMode::Append],
///     ..Capabilities::default()
/// };
/// let append = Requirement::WriteMode(WriteMode::Append);
/// assert!(check_capabilities(&declared, &[append.clone()]).is_ok());
///
/// let refused = check_capabilities(&declared, &[append, Requirement::Versioning]).unwrap_err();
/// assert_eq!(refused.missing, [Requirement::Versioning]);
/// ```
pub fn check_capabilities(
    capabilities: &Capabilities,
    needs: &[Requirement],
) -> Result<(), CapabilityError> {
    let mut missing: Vec<Requirement> = Vec::new();
    for need in needs {
        if !need.is_declared(capabilities) && !missing.contains(need) {
            missing.push(need.clone());
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(CapabilityError { missing })
    }
}
