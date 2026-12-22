//! The `Network` port: HTTP and TCP connections.

use std::time::Duration;

use crate::PortError;

/// An HTTP request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    /// The method, such as `GET`.
    pub method: String,
    /// The absolute URL.
    pub url: String,
    /// The headers, in order.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

/// An HTTP response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The headers, in order.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

/// An open TCP connection.
pub trait Connection: Send {
    /// Sends `bytes`.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the connection fails.
    fn send(&mut self, bytes: &[u8]) -> Result<(), PortError>;

    /// Receives at most `max` bytes; an empty result means the peer closed the connection.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the connection fails.
    fn receive(&mut self, max: usize) -> Result<Vec<u8>, PortError>;
}

/// HTTP and TCP connections.
pub trait Network: Send + Sync {
    /// Sends an HTTP request and returns its response.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the host does not exist, and with
    /// a [`PortError`] of its kind when the request fails.
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError>;

    /// Sends an HTTP request as [`Network::http`] does, waiting at most `timeout` for the whole
    /// exchange, and returns its response; a redirect is returned as it is, never followed.
    /// By default, [`Network::http`].
    ///
    /// # Errors
    ///
    /// Fails as [`Network::http`] does, and with [`PortError::TimedOut`] when `timeout`
    /// passes first.
    fn http_within(
        &self,
        request: &HttpRequest,
        timeout: Duration,
    ) -> Result<HttpResponse, PortError> {
        let _ = timeout;
        self.http(request)
    }

    /// Opens a TCP connection to `host` on `port`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the host does not exist, and with
    /// a [`PortError`] of its kind when the connection cannot be opened.
    fn tcp_connect(&self, host: &str, port: u16) -> Result<Box<dyn Connection>, PortError>;
}
