//! The real network: HTTPS through `reqwest` with rustls and the system's root certificates
//! (MG-REQ-0130), and TCP through the standard library.

use crate::{
    Connection, HttpRequest, HttpResponse, Network, Operation, Place, PortError, PortName, Said,
    message,
};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::redirect::Policy;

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
            request_to(&host).failed(message!(
                "ports-why-no-http-method",
                method = &request.method
            ))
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
        let address = format!("{host}:{port}");
        let stream = TcpStream::connect((host, port))
            .map_err(|error| lost(Operation::ConnectTo, &address, &error))?;
        Ok(Box::new(RealConnection { stream, address }))
    }
}

/// The host of `url`, or `the server` when it has none: a URL may hold a secret, so it is
/// never named.
fn host(url: &str) -> Said {
    let url = reqwest::Url::parse(url).ok();
    let host = url.as_ref().and_then(|url| url.host_str());
    host.map_or_else(|| message!("ports-the-server").into(), Said::from)
}

/// The place of an HTTP request to `host`.
fn request_to(host: &Said) -> Place {
    Place::new(PortName::Network, Operation::SendRequestTo, host)
}

/// The port error of `error` on `host`: [`PortError::TimedOut`] when `timeout` passed,
/// [`PortError::Failed`] when the request itself is not valid, and [`PortError::Unreachable`]
/// otherwise. It names only the host: the text of `error` can hold the URL.
fn failure(host: &Said, timeout: Duration, error: &reqwest::Error) -> PortError {
    if error.is_timeout() {
        PortError::TimedOut {
            place: request_to(host),
            after: Some(timeout),
        }
    } else if error.is_builder() {
        request_to(host).failed(message!("ports-why-invalid-request"))
    } else {
        PortError::Unreachable(request_to(host).unexplained())
    }
}

/// The port error of `error`, a failure of `operation` on the TCP connection to `address`:
/// [`PortError::TimedOut`] when the operating system gave up waiting, and
/// [`PortError::Unreachable`] otherwise.
fn lost(operation: Operation, address: &str, error: &io::Error) -> PortError {
    let place = Place::new(PortName::Network, operation, address);
    if error.kind() == io::ErrorKind::TimedOut {
        place.io(error)
    } else {
        PortError::Unreachable(place.because(error))
    }
}

/// An open TCP connection.
struct RealConnection {
    stream: TcpStream,
    /// The host and the port it is open to.
    address: String,
}

impl Connection for RealConnection {
    fn send(&mut self, bytes: &[u8]) -> Result<(), PortError> {
        self.stream
            .write_all(bytes)
            .map_err(|error| lost(Operation::SendTo, &self.address, &error))
    }

    fn receive(&mut self, max: usize) -> Result<Vec<u8>, PortError> {
        let mut buffer = vec![0; max];
        let read = self
            .stream
            .read(&mut buffer)
            .map_err(|error| lost(Operation::ReceiveFrom, &self.address, &error))?;
        buffer.truncate(read);
        Ok(buffer)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind, Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    use super::{RealNetwork, host, lost};
    use crate::{Network, Operation, message};

    #[test]
    fn mg_req_0153_a_lost_connection_timed_out_or_is_unreachable() {
        let code = |kind| lost(Operation::SendTo, "db:5432", &Error::from(kind)).code();
        assert_eq!(code(ErrorKind::TimedOut), Some("MG-0105"));
        assert_eq!(code(ErrorKind::BrokenPipe), Some("MG-0104"));
        assert_eq!(code(ErrorKind::PermissionDenied), Some("MG-0104"));
    }

    #[test]
    fn a_tcp_connection_sends_and_receives() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut asked = [0; 4];
            stream.read_exact(&mut asked).unwrap();
            stream.write_all(b"pong").unwrap();
            asked
        });
        let mut connection = RealNetwork::new().tcp_connect("127.0.0.1", port).unwrap();
        connection.send(b"ping").unwrap();
        assert_eq!(connection.receive(4).unwrap(), b"pong");
        assert_eq!(&peer.join().unwrap(), b"ping");
    }

    #[test]
    fn a_url_is_never_named() {
        assert_eq!(
            host("https://hooks.example.com/a/secret"),
            "hooks.example.com".into()
        );
        assert_eq!(
            host("hooks.example.com/a/secret"),
            message!("ports-the-server").into()
        );
    }
}
