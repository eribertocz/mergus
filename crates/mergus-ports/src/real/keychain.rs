//! The keychain of the operating system, through `keyring`.

use crate::{Keychain, Operation, Place, PortError, PortName, message};
use keyring::{Entry, Error};

/// The keychain of the operating system: Keychain Services on macOS, Credential Manager on
/// Windows and the Secret Service elsewhere.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealKeychain;

impl Keychain for RealKeychain {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, PortError> {
        match entry(service, account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(failed(Operation::Read, service, account, &error)),
        }
    }

    fn set(&self, service: &str, account: &str, value: &str) -> Result<(), PortError> {
        entry(service, account)?
            .set_password(value)
            .map_err(|error| failed(Operation::Write, service, account, &error))
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), PortError> {
        match entry(service, account)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(Error::NoEntry) => Err(PortError::NotFound(place(
                Operation::Delete,
                service,
                account,
            ))),
            Err(error) => Err(failed(Operation::Delete, service, account, &error)),
        }
    }
}

/// Returns the entry of `service` and `account`.
fn entry(service: &str, account: &str) -> Result<Entry, PortError> {
    Entry::new(service, account).map_err(|error| failed(Operation::Open, service, account, &error))
}

/// The place of `operation` on an entry, shown by its service and account.
fn place(operation: Operation, service: &str, account: &str) -> Place {
    let entry = message!("ports-keychain-entry", service, account);
    Place::new(PortName::Keychain, operation, entry)
}

/// Converts a `keyring` error into a [`PortError`]. Only the kind of the error is kept: a
/// `keyring` error can carry the bytes of an entry, which must never be shown (MG-REQ-1002).
fn failed(operation: Operation, service: &str, account: &str, error: &Error) -> PortError {
    let place = place(operation, service, account);
    match error {
        Error::NoStorageAccess(_) | Error::PlatformFailure(_) => {
            PortError::Unreachable(place.because(message!("ports-why-keychain-unreached")))
        }
        Error::BadEncoding(_) => {
            PortError::Undecodable(place.because(message!("ports-why-no-text")))
        }
        _ => place.failed(message!("ports-why-keychain-refused")),
    }
}

#[cfg(test)]
mod tests {
    use keyring::Error;

    use super::{RealKeychain, failed};
    use crate::{Keychain, Operation, PortError};

    #[test]
    fn mg_req_0153_a_keychain_failure_has_the_kind_of_its_error() {
        let failure = |error: &Error| failed(Operation::Read, "mergus", "warehouse", error);
        for error in [
            Error::NoStorageAccess("locked".into()),
            Error::PlatformFailure("no service".into()),
        ] {
            assert_eq!(failure(&error).code(), Some("MG-0104"));
        }
        // The bytes of the entry are never shown (MG-REQ-1002).
        let undecodable = failure(&Error::BadEncoding(b"hunter2\xff".to_vec()));
        assert_eq!(undecodable.code(), Some("MG-0109"));
        assert!(!format!("{undecodable:?} {undecodable}").contains("hunter2"));
        let other = failure(&Error::Invalid("account".into(), "empty".into()));
        assert_eq!(other.code(), None);
        let place = "the keychain entry of service `mergus` and account `warehouse`";
        assert!(crate::said(&other).contains(place), "{other}");
    }

    /// A machine without a keychain fails with `Unreachable`; one with a keychain has no entry for
    /// this account. Either way nothing is written.
    #[test]
    fn real_keychain_reports_a_missing_entry_or_an_unreachable_keychain() {
        let keychain = RealKeychain;
        let account = "mergus_ports_test_missing_entry";
        let deleted = keychain.delete("mergus-ports-test", account).unwrap_err();
        match keychain.get("mergus-ports-test", account) {
            Ok(value) => {
                assert_eq!(value, None);
                // A keychain that is not reached has no entry to miss.
                assert!(matches!(deleted, PortError::NotFound(_)), "{deleted:?}");
            }
            Err(error) => {
                assert!(matches!(error, PortError::Unreachable(_)), "{error:?}");
                // What is not kept is never said to be.
                assert!(keychain.set("mergus-ports-test", account, "x").is_err());
            }
        }
    }
}
