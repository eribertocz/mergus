//! The `mergus_ui` contract, version 1, generated from `schemas/mergus_ui/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus ui --json` prints as soon as its server listens: where to open the interface of the project (MG-REQ-1430).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusUi {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The address to open, on `127.0.0.1`, with the token of the session after `#`; it opens one session, within 60 seconds.
    pub address: String,
}

impl crate::Contract for MergusUi {
    const NAME: &'static str = "mergus_ui";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_ui/v1/schema.json");
}
