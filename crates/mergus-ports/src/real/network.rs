//! The real network: HTTPS through `reqwest` with rustls and the system's root certificates
//! (MG-REQ-0130), and TCP through the standard library.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::redirect::Policy;

use crate::{Connection, HttpRequest, HttpResponse, Network, PortError};

/// How long [`Network::http`] waits for one exchange.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// The operating system's network. It follows no redirect: a `3xx` response is returned.
#[derive(Debug, Default)]
pub struct RealNetwork;

impl RealNetwork {
    /// Returns the real network.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Network for RealNetwork {
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError> {
        self.http_within(request, DEFAULT_TIMEOUT)
    }

    fn http_within(
        &self,
        request: &HttpRequest,
        timeout: Duration,
    ) -> Result<HttpResponse, PortError> {
        let host = host(&request.url);
        let failed = |error: &reqwest::Error| failure(&host, timeout, error);
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(timeout)
            .build()
            .map_err(|error| failed(&error))?;
        let method = reqwest::Method::from_bytes(request.method.as_bytes()).map_err(|_| {
            PortError::Failed(format!("`{}` is not an HTTP method", request.method))
        })?;
        let mut builder = client
            .request(method, request.url.as_str())
            .body(request.body.clone());
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let response = builder.send().map_err(|error| failed(&error))?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        let body = response.bytes().map_err(|error| failed(&error))?.to_vec();
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }

    fn tcp_connect(&self, host: &str, port: u16) -> Result<Box<dyn Connection>, PortError> {
        let stream = TcpStream::connect((host, port)).map_err(|error| {
            PortError::Failed(format!("`{host}:{port}` cannot be reached: {error}"))
        })?;
        Ok(Box::new(RealConnection { stream }))
    }
}

/// The host of `url`, or `the server` when it has none: a URL may hold a secret, so it is
/// never named.
fn host(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "the server".to_owned())
}

/// The port error of `error` on `host`: [`PortError::TimedOut`] when `timeout` passed, and
/// [`PortError::Failed`] otherwise, naming only the host.
fn failure(host: &str, timeout: Duration, error: &reqwest::Error) -> PortError {
    if error.is_timeout() {
        PortError::TimedOut {
            program: host.to_owned(),
            after: timeout,
        }
    } else {
        PortError::Failed(format!("`{host}` cannot be reached"))
    }
}

/// An open TCP connection.
struct RealConnection {
    stream: TcpStream,
}

impl Connection for RealConnection {
    fn send(&mut self, bytes: &[u8]) -> Result<(), PortError> {
        self.stream
            .write_all(bytes)
            .map_err(|error| PortError::Failed(format!("the connection failed: {error}")))
    }

    fn receive(&mut self, max: usize) -> Result<Vec<u8>, PortError> {
        let mut buffer = vec![0; max];
        let read = self
            .stream
            .read(&mut buffer)
            .map_err(|error| PortError::Failed(format!("the connection failed: {error}")))?;
        buffer.truncate(read);
        Ok(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::host;

    #[test]
    fn a_url_is_never_named() {
        assert_eq!(
            host("https://hooks.example.com/a/secret"),
            "hooks.example.com"
        );
        assert_eq!(host("hooks.example.com/a/secret"), "the server");
    }
}
