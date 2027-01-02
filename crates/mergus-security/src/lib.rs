//! Secret resolution, PII handling, hash chains.
//!
//! A secret reference is `{ secret = "<name>" }` or `{ file = "<path>" }` ([`Reference`],
//! MG-REQ-1008), and [`SecretPlaces`] resolves both. A name is a [`SecretRef`]: [`resolve`] looks it up in the
//! environment variable `MERGUS_SECRET_<NAME>`, then in the operating system keychain under
//! the service `mergus` and the account `<name>`, through the ports given by the caller
//! (MG-REQ-1001). The value comes back as a [`SecretString`], which cannot be printed,
//! formatted, serialized or logged (MG-REQ-1002). No `.env` file is ever read (MG-REQ-1005).
//!
//! [`origin`] follows the same chain and returns which link answered, a [`SecretOrigin`],
//! without the value, for `mergus doctor` (MG-REQ-1004).
//!
//! [`python_command`] builds the command of the Python process, with only an allowlisted
//! environment, so
//! no `MERGUS_SECRET_*` variable or cloud SDK credential is in it (MG-REQ-1003) and no secret
//! reaches Python (MG-REQ-0006).
//!
//! [`store`] writes a value into the keychain entry of a reference, for `mergus secret set`
//! (MG-REQ-1007); [`check`] makes the same checks without writing, for `--dry-run`.
//!
//! [`detect`] names the [`PiiKind`] of a new column by its name and by patterns on a sample
//! it never stores (MG-REQ-1032). [`pii_key`] resolves the secret `pii_key` into a
//! [`PiiKey`], whose [`PiiKey::pseudonym`] is the hex HMAC-SHA256 of a value normalized by a
//! [`NormalForm`] (MG-REQ-1033).
//!
//! [`PiiDecisions`] reads the `[pii]` table of a source: a [`PiiDecision`] per column, and
//! the [`PiiLabel`] it gives the raw column (MG-REQ-1031). [`run_pii_key`] resolves the key
//! once per run, only when a decision pseudonymizes (MG-REQ-1033.1).
//!
//! [`project_labels`] labels every raw table and every model output column, following each
//! model's [`ColumnLineage`](mergus_plan::ColumnLineage) (MG-REQ-1035): a [`TableLabels`] per
//! table. [`ModelPii`] reads a model's `pii` option, whose `none` entries remove labels and
//! whose `allow` entries let [`gold_gate`] publish a gold column labelled `pii` (MG-REQ-1036).
//!
//! [`sign`] gives the `X-Mergus-Signature` of an alert, the HMAC-SHA256 of its exact bytes
//! keyed by the secret `signing_key` of `[alerts]` (MG-REQ-1124.3).
//!
//! [`arguments`] shows the arguments of a command without their secrets, and [`Hidden`] takes them
//! out of any other text (MG-REQ-1002).
//!
//! [`Witness`] asserts INV-06 at runtime (MG-REQ-0145): it remembers every secret value read
//! through the environment and the keychain it wraps, and its [`Witness::writer`] refuses to
//! write one to an output.
//!
//! [`verify_audit`] walks the hash chain of the audit log: each line names, in `previous`, the
//! SHA-256 of the line before it ([`line_hash`]) and counts itself in `sequence`
//! (MG-REQ-1054.2); [`link_after`] gives both for the line that follows another one.

#![forbid(unsafe_code)]

mod arguments;
mod audit;
mod decision;
mod detect;
mod error;
mod inherited;
mod labels;
mod model_pii;
mod pseudonym;
mod python;
mod reference;
mod resolve;
mod signature;
mod store;
mod witness;

pub use arguments::{Hidden, argument, arguments};
pub use audit::{
    AuditCheck, AuditFinding, FIRST_PREVIOUS, PREVIOUS, SEQUENCE, line_hash, link_after,
    verify_audit,
};
pub use decision::{PiiDecision, PiiDecisions, PiiLabel, run_pii_key};
pub use detect::{PiiKind, detect, detect_name, detect_sample};
pub use error::SecretError;
pub use inherited::inherited_environment;
pub use labels::{GOLD_PII, LabelModel, TableLabels, gold_gate, project_labels};
pub use model_pii::{ModelPii, PiiEntry, PiiOptionError};
pub use pseudonym::{
    NormalForm, PII_KEY, PII_KEY_DEV, PII_KEY_MIN_BYTES, PiiKey, PiiKeyError, pii_key, pii_key_name,
};
pub use python::python_command;
pub use reference::{Reference, SecretRef};
pub use resolve::{KEYCHAIN_SERVICE, SecretOrigin, SecretPlaces, origin, resolve};
pub use secrecy::{ExposeSecret, SecretString};
pub use signature::sign;
pub use store::{StoreError, check, store};
pub use witness::{
    INV_06, SecretLeak, Witness, WitnessedEnvironment, WitnessedKeychain, WitnessedWrite,
};
