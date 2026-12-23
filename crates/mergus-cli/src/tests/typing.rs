//! What the user types at the question of an irreversible command (MG-REQ-1307), and the
//! standard input, network and ops database of a machine that has none.

use std::cell::RefCell;

use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Connection, Database, HttpRequest, HttpResponse, Network, Place, PortError, PortName,
};

use crate::confirm::{Confirmations, Typed};
use crate::run::SecretInput;

/// What the user types on a terminal at a question: its lines, in order; the end of the input
/// after them.
pub(crate) struct Typing(RefCell<std::vec::IntoIter<String>>);

impl Typing {
    /// The lines of `typed`.
    pub(crate) fn new(typed: &str) -> Self {
        let lines: Vec<String> = typed.lines().map(str::to_owned).collect();
        Self(RefCell::new(lines.into_iter()))
    }
}

impl Confirmations for Typing {
    fn answer(&self, cancel: &mergus_runtime::CancelToken) -> Typed {
        if cancel.is_cancelled() {
            return Typed::Cancelled;
        }
        self.0.borrow_mut().next().map_or(Typed::End, Typed::Line)
    }
}

/// Standard input that is not a terminal and holds nothing.
pub(crate) struct NoInput;

impl SecretInput for NoInput {
    fn is_terminal(&self) -> bool {
        false
    }

    fn hidden_line(&self) -> Option<String> {
        None
    }

    fn all(&self) -> Option<String> {
        Some(String::new())
    }
}

/// A machine with no network: every host is unknown.
pub(crate) struct NoNetwork;

impl Network for NoNetwork {
    fn http(&self, _: &HttpRequest) -> Result<HttpResponse, PortError> {
        let place = Place::new(PortName::Network, "send a request to", "a host");
        Err(PortError::Unreachable(place.because("no network")))
    }

    fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
        let place = Place::new(PortName::Network, "connect to", host);
        Err(PortError::Unreachable(place.because("no network")))
    }
}

/// The ops database of the simulated ports: `ops.duckdb` cannot be a real file on the
/// simulated file system, so each connection is a real DuckDB in memory.
pub(crate) struct MemoryOps(pub(crate) RealDatabase);

impl Database for MemoryOps {
    fn connect(
        &self,
        _location: &mergus_ports::DatabaseLocation,
    ) -> Result<Box<dyn mergus_ports::DatabaseConnection>, mergus_ports::PortError> {
        self.0.connect(&mergus_ports::DatabaseLocation::InMemory)
    }
}
