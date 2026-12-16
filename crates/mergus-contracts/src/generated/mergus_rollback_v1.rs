//! The `mergus_rollback` contract, version 1, generated from `schemas/mergus_rollback/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus rollback <env> --json` prints: the manifest withdrawn and the one the pointer of the environment names after it (MG-REQ-1226.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusRollback {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The environment rolled back.
    pub environment: String,
    /// The manifest the pointer named before the rollback, now withdrawn.
    pub withdrawn_manifest_id: String,
    /// The previous manifest, the one the pointer names after the rollback.
    pub manifest_id: String,
    /// When the manifest `manifest_id` was published, as in that manifest.
    pub published_at: String,
    /// Whether the command ran with `--dry-run` and changed nothing (MG-REQ-1226.5).
    pub dry_run: bool,
}

impl crate::Contract for MergusRollback {
    const NAME: &'static str = "mergus_rollback";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_rollback/v1/schema.json");
}
