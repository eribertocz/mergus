//! Validation before emitting (MG-REQ-0203).
//!
//! A contract document becomes a [`ValidDocument`] only by passing [`validate`]. Code that
//! writes or prints a contract document takes a [`ValidDocument`], so a document that fails
//! validation cannot be emitted.

use crate::validate::listed;
use crate::{Text, Told, displayed, text};
use serde::Serialize;
use serde_json::Value;
use thiserror::Error;

use crate::schema::SchemaError;
use crate::validate::{Violation, check_against};

/// A contract type generated from its schema in `schemas/` (MG-REQ-0202).
///
/// ```
/// use mergus_contracts::Contract;
/// use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
///
/// /// The file name of a document of the contract `T`.
/// fn file_name<T: Contract>() -> String {
///     format!("{}_v{}.json", T::NAME, T::VERSION)
/// }
///
/// assert_eq!(file_name::<MergusRollback>(), "mergus_rollback_v1.json");
/// ```
pub trait Contract: Serialize {
    /// The name of the contract: the name of its directory in `schemas/`.
    const NAME: &'static str;
    /// The version of its schema: the `v<version>` directory in `schemas/<name>/`.
    const VERSION: u32;
    /// The full semantic version of its schema, `MAJOR.MINOR.PATCH`: the text of the file
    /// `VERSION` next to it (MG-REQ-0204). Its major part is [`Contract::VERSION`].
    const SEMANTIC_VERSION: &'static str;
    /// The text of its JSON Schema.
    const SCHEMA: &'static str;
}

/// The schema of one contract, as the generated registry lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContractSchema {
    /// The name of the contract.
    pub name: &'static str,
    /// The version of its schema.
    pub version: u32,
    /// The text of its JSON Schema.
    pub schema: &'static str,
}

impl ContractSchema {
    /// Returns the schema of the contract `T`.
    ///
    /// ```
    /// use mergus_contracts::ContractSchema;
    /// use mergus_contracts::generated::mergus_rollback_v1::MergusRollback;
    ///
    /// let schema = ContractSchema::of::<MergusRollback>();
    /// assert_eq!((schema.name, schema.version), ("mergus_rollback", 1));
    /// ```
    pub const fn of<T: Contract>() -> Self {
        Self {
            name: T::NAME,
            version: T::VERSION,
            schema: T::SCHEMA,
        }
    }
}

/// A contract document that matches its schema, ready to be written or printed.
#[derive(Clone, Debug, PartialEq)]
pub struct ValidDocument {
    contract: &'static str,
    value: Value,
}

impl ValidDocument {
    /// The name of the contract of the document.
    ///
    /// ```
    /// use mergus_contracts::{read, validate};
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
    /// let valid = validate(&read::<MergusRollback>(&document)?)?;
    /// assert_eq!(valid.contract(), "mergus_rollback");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn contract(&self) -> &'static str {
        self.contract
    }

    /// The document as a JSON value.
    ///
    /// ```
    /// use mergus_contracts::{read, validate};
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
    /// let valid = validate(&read::<MergusRollback>(&document)?)?;
    /// assert_eq!(valid.value()["environment"], "prod");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// The bytes to hash or sign: the canonical JSON of the document (MG-REQ-0208).
    ///
    /// ```
    /// use mergus_contracts::{read, validate};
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
    /// let valid = validate(&read::<MergusRollback>(&document)?)?;
    /// assert!(valid.hash_input().starts_with(br#"{"contract":"mergus_rollback","#));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn hash_input(&self) -> Vec<u8> {
        crate::canonical::canonical_json(&self.value).into_bytes()
    }

    /// Takes the document as a JSON value.
    ///
    /// ```
    /// use mergus_contracts::{read, validate};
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
    /// let valid = validate(&read::<MergusRollback>(&document)?)?;
    /// assert_eq!(valid.into_value(), document);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn into_value(self) -> Value {
        self.value
    }
}

/// Why a contract document cannot be emitted. Every variant is an internal error: the
/// document Mergus built does not match the contract it claims to follow, and the run ends.
#[derive(Debug, Error)]
pub enum EmitError {
    /// The document cannot be serialized to JSON.
    Serialize {
        /// The name of the contract.
        contract: &'static str,
        /// The serializer's message.
        message: String,
    },
    /// The schema of the contract cannot be used.
    Schema {
        /// The name of the contract.
        contract: &'static str,
        /// What is wrong with the schema.
        source: SchemaError,
    },
    /// The document does not match the schema of its contract.
    Invalid {
        /// The name of the contract.
        contract: &'static str,
        /// Every way the document breaks the schema.
        violations: Vec<Violation>,
    },
}

impl Told for EmitError {
    fn text(&self) -> Text {
        match self {
            Self::Serialize { contract, message } => {
                text!("contracts-serialize", contract, message)
            }
            Self::Schema { contract, source } => text!("contracts-schema", contract, source),
            Self::Invalid {
                contract,
                violations,
            } => text!(
                "contracts-invalid",
                contract,
                violations = listed(violations)
            ),
        }
    }
}

displayed!(EmitError);

/// Serializes `document` and validates it against the schema of its contract.
///
/// # Errors
///
/// Fails with [`EmitError::Serialize`] if the document cannot be serialized, with
/// [`EmitError::Schema`] if the schema of the contract cannot be used, and with
/// [`EmitError::Invalid`] if the document does not match it.
///
/// ```
/// use mergus_contracts::{read, validate};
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
/// let mut rollback: MergusRollback = read(&document)?;
/// assert_eq!(validate(&rollback)?.value(), &document);
///
/// // A document of another contract is not emitted.
/// rollback.contract = "mergus_status".to_owned();
/// assert!(validate(&rollback).is_err());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn validate<T: Contract>(document: &T) -> Result<ValidDocument, EmitError> {
    validate_with(document, T::SCHEMA)
}

/// Serializes `document` and validates it against `schema`, that of one version of its contract.
///
/// # Errors
///
/// Fails as [`validate`] does.
pub(crate) fn validate_with<T: Contract>(
    document: &T,
    schema: &str,
) -> Result<ValidDocument, EmitError> {
    let contract = T::NAME;
    let value = serde_json::to_value(document).map_err(|error| EmitError::Serialize {
        contract,
        message: error.to_string(),
    })?;
    let violations =
        check_against(schema, &value).map_err(|source| EmitError::Schema { contract, source })?;
    if violations.is_empty() {
        Ok(ValidDocument { contract, value })
    } else {
        Err(EmitError::Invalid {
            contract,
            violations,
        })
    }
}
