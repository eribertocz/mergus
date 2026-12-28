//! The `Random` port: random numbers and identifiers.

use crate::{Operation, Place, PortError, PortName, message};

/// Random numbers and identifiers.
pub trait Random: Send + Sync {
    /// Returns a random 64-bit number.
    fn next_u64(&self) -> u64;

    /// Fills `bytes` with random bytes.
    fn fill(&self, bytes: &mut [u8]);

    /// Fills `bytes` with randomness of the operating system, fit for a secret such as the
    /// token of a session (MG-REQ-1431.1), which the numbers of the other methods are not. The
    /// default has none and fails.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the system gives none; `bytes` hold no
    /// secret then.
    fn fill_secret(&self, bytes: &mut [u8]) -> Result<(), PortError> {
        let _ = bytes;
        Err(Place::new(
            PortName::Random,
            Operation::Draw,
            message!("ports-a-secret"),
        )
        .failed(message!("ports-why-none")))
    }
}
