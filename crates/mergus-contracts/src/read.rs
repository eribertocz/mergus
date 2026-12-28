//! Reading a contract document Mergus owns (MG-REQ-0206).
//!
//! A minor version only adds optional fields (MG-REQ-0204), and `contract-compatibility`
//! refuses any other change that keeps the major version. So the latest schema of a major
//! version accepts every document of its older minor versions, and [`read`] checks documents
//! against that schema.

use crate::validate::listed;
use crate::{Text, Told, displayed, text};
use serde::de::DeserializeOwned;
use serde_json::Value;
use thiserror::Error;

use crate::emit::Contract;
use crate::schema::SchemaError;
use crate::validate::{Violation, check_against};

/// Why a document cannot be read as a contract.
#[derive(Debug, Error)]
pub enum ReadError {
    /// The schema of the contract cannot be used.
    Schema {
        /// The name of the contract.
        contract: &'static str,
        /// What is wrong with the schema.
        source: SchemaError,
    },
    /// The document does not match the schema of the contract: it belongs to another
    /// contract or major version, or to a newer minor version than this one knows.
    Invalid {
        /// The name of the contract.
        contract: &'static str,
        /// Every way the document breaks the schema.
        violations: Vec<Violation>,
    },
    /// The document matches the schema but not the generated type.
    Deserialize {
        /// The name of the contract.
        contract: &'static str,
        /// The deserializer's message.
        message: String,
    },
}

impl Told for ReadError {
    fn text(&self) -> Text {
        match self {
            Self::Schema { contract, source } => text!("contracts-read-schema", contract, source),
            Self::Invalid {
                contract,
                violations,
            } => text!(
                "contracts-read-invalid",
                contract,
                violations = listed(violations)
            ),
            Self::Deserialize { contract, message } => {
                text!("contracts-deserialize", contract, message)
            }
        }
    }
}

displayed!(ReadError);

/// Reads `document` as the contract `T`: any minor version of its major version up to the
/// latest this build knows.
///
/// # Errors
///
/// Fails with [`ReadError::Schema`] if the schema of the contract cannot be used, with
/// [`ReadError::Invalid`] if the document does not match it, and with
/// [`ReadError::Deserialize`] if it cannot be turned into `T`.
///
/// ```
/// use mergus_contracts::{read};
/// use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
/// use serde_json::json;
///
/// let document = json!({
///     "contract": "mergus_rollback",
///     "contract_version": 1,
///     "environment": "prod",
///     "withdrawn_manifest_id": "m2",
///     "manifest_id": "m1",
///     "published_at": "2026-01-15T10:00:00.000Z",
///     "dry_run": false,
/// });
/// let rollback: MergusRollback = read(&document)?;
/// assert_eq!(rollback.manifest_id, "m1");
/// assert!(read::<MergusRollback>(&json!({"contract": "mergus_rollback"})).is_err());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn read<T: Contract + DeserializeOwned>(document: &Value) -> Result<T, ReadError> {
    let contract = T::NAME;
    let violations = check_against(T::SCHEMA, document)
        .map_err(|source| ReadError::Schema { contract, source })?;
    if !violations.is_empty() {
        return Err(ReadError::Invalid {
            contract,
            violations,
        });
    }
    T::deserialize(document).map_err(|error| ReadError::Deserialize {
        contract,
        message: error.to_string(),
    })
}
