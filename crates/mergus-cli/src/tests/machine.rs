//! The parts of a simulated machine that hold nothing: no Python interpreter, an empty
//! standard input, no network.

use std::path::Path;

use mergus_ports::{Connection, HttpRequest, HttpResponse, Network, PortError};

use crate::run::{Interpreters, SecretInput};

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
