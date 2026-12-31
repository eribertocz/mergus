//! The `Random` port: random numbers and identifiers.

use std::time::Duration;

use crate::{Operation, Place, PortError, PortName, message};

/// How many times what failed with a transient error is tried again (MG-REQ-0736.1).
pub const RETRIES: u32 = 3;

/// The wait before the first retry; each next one waits twice as long (MG-REQ-0736.1).
const FIRST_WAIT: Duration = Duration::from_secs(60);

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

/// The wait before the retry after attempt `attempt`, counted from 0: `2^attempt` minutes, 4 at
/// most, times a factor from 0.8 to 1.2 (MG-REQ-0736.1).
#[must_use]
pub fn retry_wait(attempt: u32, random: &dyn Random) -> Duration {
    let per_mille = 800 + u32::try_from(random.next_u64() % 401).unwrap_or_default();
    (FIRST_WAIT * (1 << attempt.min(RETRIES - 1))) * per_mille / 1000
}
