//! The ops database while another process holds it: the finalizer of another run writes it, or
//! the server of `mergus ui` reads its incidents, each for a moment (MG-REQ-1430.3).

use std::time::Duration;

use mergus_ports::{Clock, Database, DatabaseConnection, DatabaseLocation, PortError};

/// How long it waits for a busy ops database, as the check of alerts does (MG-REQ-1124.6).
const BUSY: Duration = Duration::from_secs(10);

/// How long it waits between two tries.
const BUSY_PAUSE: Duration = Duration::from_millis(250);

/// The database that opens the ops database, waiting up to 10 seconds while another process
/// holds it. It does nothing else: the ops tables need no more than a connection.
#[derive(Clone, Copy)]
pub struct Waiting<'a> {
    database: &'a dyn Database,
    clock: &'a dyn Clock,
}

impl<'a> Waiting<'a> {
    /// `database`, waiting on `clock`.
    #[must_use]
    pub fn new(database: &'a dyn Database, clock: &'a dyn Clock) -> Self {
        Self { database, clock }
    }

    /// The same database, which does not wait: for what tries again by itself.
    #[must_use]
    pub fn at_once(self) -> &'a dyn Database {
        self.database
    }
}

impl Database for Waiting<'_> {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let start = self.clock.monotonic().elapsed();
        loop {
            match self.database.connect(location) {
                // DuckDB gives a held file no kind of its own: a missing, unreadable or broken
                // one has its kind, and waiting would not mend it.
                Err(PortError::Conflict(_) | PortError::Failed(_))
                    if self.clock.monotonic().elapsed().saturating_sub(start) < BUSY =>
                {
                    self.clock.sleep(BUSY_PAUSE);
                }
                connected => return connected,
            }
        }
    }
}
