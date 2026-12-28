//! What the user types at the question of an irreversible command (MG-REQ-1307), and the
//! standard input, network and ops database of a machine that has none.

use std::cell::RefCell;

use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Connection, Database, HttpRequest, HttpResponse, Network, Operation, Place, PortError, PortName,
};

use mergus_runtime::{Answer, Asked, CancelToken, Person};

/// Who sits at a simulated terminal, and what standard input holds for a secret.
pub(crate) struct Console<'a> {
    /// The lines typed at a question, in order, when standard input is a terminal; the end of
    /// the input after them.
    typed: Option<RefCell<std::vec::IntoIter<String>>>,
    /// Whether standard error is a terminal.
    terminal: bool,
    /// Who gives a secret.
    stdin: &'a dyn Person,
}

impl<'a> Console<'a> {
    /// A terminal where the user types `typed`, whose standard error is a `terminal` or not,
    /// and `stdin`, who gives a secret.
    pub(crate) fn new(typed: Option<&str>, terminal: bool, stdin: &'a dyn Person) -> Self {
        let lines = |typed: &str| typed.lines().map(str::to_owned).collect::<Vec<_>>();
        Self {
            typed: typed.map(|typed| RefCell::new(lines(typed).into_iter())),
            terminal,
            stdin,
        }
    }
}

impl Person for Console<'_> {
    fn can_answer(&self, asked: Asked) -> bool {
        match asked {
            Asked::Choice => self.typed.is_some(),
            Asked::Confirmation | Asked::Address => self.typed.is_some() && self.terminal,
            Asked::Secret => self.stdin.can_answer(asked),
        }
    }

    fn answer(&self, asked: Asked, cancel: &CancelToken) -> Answer {
        if asked == Asked::Secret {
            return self.stdin.answer(asked, cancel);
        }
        if asked == Asked::Confirmation && cancel.is_cancelled() {
            return Answer::Cancelled;
        }
        let line = self.typed.as_ref().and_then(|it| it.borrow_mut().next());
        line.map_or(Answer::Nothing, Answer::Text)
    }
}

/// Standard input that is not a terminal and holds nothing.
pub(crate) struct NoInput;

impl Person for NoInput {
    fn can_answer(&self, _: Asked) -> bool {
        false
    }

    fn answer(&self, _: Asked, _: &CancelToken) -> Answer {
        Answer::Text(String::new())
    }
}

/// A machine with no network: every host is unknown.
pub(crate) struct NoNetwork;

impl Network for NoNetwork {
    fn http(&self, _: &HttpRequest) -> Result<HttpResponse, PortError> {
        let place = Place::new(PortName::Network, Operation::SendRequestTo, "a host");
        Err(PortError::Unreachable(place.because("no network")))
    }

    fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
        let place = Place::new(PortName::Network, Operation::ConnectTo, host);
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
