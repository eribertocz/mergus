//! What the user types at the question of an irreversible command (MG-REQ-1307), and the
//! standard input, Python and network of a machine that has none.

use std::cell::RefCell;

use std::path::Path;

use mergus_ports::{Connection, HttpRequest, HttpResponse, Network, PortError};

use crate::confirm::{Confirmations, Typed};
use crate::run::{Interpreters, SecretInput};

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

/// A machine without a Python interpreter: the simulated ports run no child.
pub(crate) struct NoPython;

impl Interpreters for NoPython {
    fn locate(
        &self,
        root: &Path,
        _env: Vec<(String, String)>,
    ) -> Result<Box<dyn mergus_ports::Python>, mergus_ports::PortError> {
        Err(mergus_ports::PortError::PythonNotFound {
            searched: vec![root.join(".venv/bin/python").display().to_string()],
        })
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
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError> {
        Err(PortError::NotFound(request.url.clone()))
    }

    fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
        Err(PortError::NotFound(host.to_owned()))
    }
}
