//! A server of a small UI, and a browser that sends exactly what a test writes.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mergus_http::Server;
use mergus_ports::real::{RealClock, RealNetwork};
use mergus_ports::{Clock as _, Connection, Network as _, PortError};
use mergus_runtime::{Interface as _, Listening, LiveEvent, Offer};

/// The token and the session of a test.
pub const TOKEN: &str = "0123456789abcdef";
pub const SESSION: &str = "fedcba9876543210";

/// The files of the UI: a page, a style, and a piece with its document and its script.
pub const FILES: [(&str, &[u8]); 7] = [
    ("index.html", b"<!doctype html><title>Mergus</title>"),
    ("page-1a2b3c4d.css", b"body{}"),
    ("ceyx.ui_manifest.json", MANIFEST),
    ("_host/fonts-1a2b3c4d.woff2", b"font"),
    (
        "pieces/home/index.html",
        b"<!doctype html><title>Home</title>",
    ),
    ("pieces/home-1a2b3c4d.js", b"start()"),
    ("pieces/secret-1a2b3c4d.js", b"of nobody"),
];

const MANIFEST: &[u8] = br#"{"module": "mergus", "backend": {"base": "", "paths": []},
  "pieces": [{"id": "home", "document": "home/index.html", "files": [
    {"path": "home/index.html", "type": "text/html; charset=utf-8", "sha256": "0"},
    {"path": "home-1a2b3c4d.js", "type": "text/javascript", "sha256": "0"}]}]}"#;

/// A server that listens, whose command is the test.
pub struct Site {
    pub listening: Box<dyn Listening>,
    pub port: u16,
}

/// What the server answered.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    /// Its headers, their names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Answer {
    /// The only value of the header `name`; `None` when there is none.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut found = self.headers.iter().filter(|(known, _)| known == name);
        let value = found.next().map(|(_, value)| value.as_str());
        assert!(found.next().is_none(), "two `{name}`: {self:?}");
        value
    }
}

impl Site {
    /// A new server on a free port.
    pub fn new() -> Self {
        let files = FILES.map(|(path, bytes)| (path.to_owned(), bytes));
        let listening = Server::with(files).listen(None, "start").unwrap();
        let address = listening.address();
        let port = address.trim_end_matches('/').rsplit(':').next().unwrap();
        let port = port.parse().unwrap();
        Self { listening, port }
    }

    /// The server, with an open session.
    pub fn with_session() -> Self {
        let site = Self::new();
        site.offer(TOKEN, SESSION);
        let answer = site.exchange(TOKEN);
        assert_eq!(answer.status, 204, "{answer:?}");
        site
    }

    pub fn offer(&self, token: &str, session: &str) {
        self.listening.offer(Offer {
            token: token.to_owned(),
            session: session.to_owned(),
        });
    }

    /// The exchange of `token`, as the page asks for it.
    pub fn exchange(&self, token: &str) -> Answer {
        let body = format!("{{\"token\":\"{token}\"}}");
        let headers = "X-Mergus-Request: 1\r\nContent-Type: application/json\r\n";
        self.ask("POST", "/api/v1/session", headers, &body)
    }

    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// The header of the cookie of the session.
    pub fn cookie(&self) -> String {
        format!("Cookie: mergus_{}={SESSION}\r\n", self.port)
    }

    /// Sends a request with the `Host` of the server and `headers`, each with its line ending.
    pub fn ask(&self, method: &str, path: &str, headers: &str, body: &str) -> Answer {
        let host = self.host();
        self.send(&format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Content-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        ))
    }

    /// Sends the bytes of `request`, whose connection closes after the answer.
    pub fn send(&self, request: &str) -> Answer {
        let mut connection = self.connect();
        connection.send(request.as_bytes()).unwrap();
        let mut bytes = Vec::new();
        loop {
            let part = connection.receive(1 << 16).unwrap();
            if part.is_empty() {
                break;
            }
            bytes.extend(part);
        }
        read(&String::from_utf8(bytes).unwrap())
    }

    pub fn connect(&self) -> Box<dyn Connection> {
        let connection = RealNetwork::new().tcp_connect("127.0.0.1", self.port);
        Box::new(InTime(Some(connection.unwrap())))
    }

    /// Opens the stream of events with `query` and `headers`.
    pub fn stream(&self, query: &str, headers: &str) -> Stream {
        let mut connection = self.connect();
        let (host, cookie) = (self.host(), self.cookie());
        let request =
            format!("GET /api/v1/events{query} HTTP/1.1\r\nHost: {host}\r\n{cookie}{headers}\r\n");
        connection.send(request.as_bytes()).unwrap();
        Stream {
            connection,
            text: String::new(),
        }
    }

    pub fn tell(&self, name: &'static str, data: &str) {
        self.listening.tell(LiveEvent {
            name,
            data: data.to_owned(),
        });
    }
}

/// A connection whose test fails when nothing comes for longer than [`SOON`].
struct InTime(Option<Box<dyn Connection>>);

impl Connection for InTime {
    fn send(&mut self, bytes: &[u8]) -> Result<(), PortError> {
        self.0.as_mut().unwrap().send(bytes)
    }

    fn receive(&mut self, max: usize) -> Result<Vec<u8>, PortError> {
        let mut connection = self.0.take().unwrap();
        let (sender, received) = mpsc::channel();
        // A read cannot be stopped: one that never ends is left to its thread.
        thread::spawn(move || {
            let part = connection.receive(max);
            let _ = sender.send((connection, part));
        });
        let (connection, part) = received.recv_timeout(SOON).expect("nothing came");
        self.0 = Some(connection);
        part
    }
}

/// The answer in `text`, which closes its connection.
fn read(text: &str) -> Answer {
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text, ""));
    let mut lines = head.lines();
    let status = lines.next().unwrap_or_default().split(' ').nth(1);
    Answer {
        status: status.unwrap_or_default().parse().unwrap(),
        headers: lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned()))
            .collect(),
        body: body.to_owned(),
    }
}

/// A stream of events, read as it comes.
pub struct Stream {
    connection: Box<dyn Connection>,
    /// All that came, with the sizes of the chunks.
    pub text: String,
}

impl Stream {
    /// Reads until `wanted` came.
    pub fn until(&mut self, wanted: &str) -> &str {
        // What comes may be only the signs that the server is there, or the same again.
        let clock = RealClock::new();
        while !self.text.contains(wanted) {
            let waited = clock.monotonic().elapsed();
            assert!(waited < SOON, "no `{wanted}` came");
            assert!(self.read(), "it ended before `{wanted}`: {}", self.text);
        }
        &self.text
    }

    /// Reads until the server ends it.
    pub fn read_end(&mut self) -> &str {
        let clock = RealClock::new();
        while self.read() {
            assert!(clock.monotonic().elapsed() < SOON, "it never ends");
        }
        &self.text
    }

    /// Reads what is there; false when the server ended the stream.
    fn read(&mut self) -> bool {
        let part = self.connection.receive(1 << 16).unwrap_or_default();
        self.text.push_str(&String::from_utf8_lossy(&part));
        // The last chunk of a body is empty.
        !part.is_empty() && !self.text.ends_with("\r\n0\r\n\r\n")
    }

    /// The identifier of the event whose data is `data`.
    pub fn id_of(&mut self, data: &str) -> String {
        let ending = format!("data: {data}\n\n");
        let text = self.until(&ending);
        let before = &text[..text.find(&ending).unwrap()];
        let id = before.rsplit("id: ").next().unwrap();
        id.lines().next().unwrap().to_owned()
    }
}

/// How long a test waits for what must happen.
pub const SOON: Duration = Duration::from_secs(20);
