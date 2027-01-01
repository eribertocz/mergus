//! Every name the binary shows, derived from the one product name (MG-REQ-1325).
//!
//! Nothing else in this crate spells the product name: help, completions and messages
//! take it from here.

use mergus_contracts::names::BINARY;

/// The product name, as the binary, help, completions and messages show it.
pub(crate) const PRODUCT: &str = BINARY;

/// The version of Mergus, which names the environment of its Python and what it writes.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_is_the_contract_binary_name() {
        assert_eq!(PRODUCT, mergus_contracts::names::BINARY);
    }
}
