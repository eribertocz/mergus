//! What serves the interface of a project to a browser: the server of `mergus ui`, which the
//! edge gives (MG-REQ-1430).
//!
//! The server speaks HTTP and knows nothing of a project. The command decides what a session is
//! worth, tells what happens in the project and does what a page asks.

use std::fmt;
use std::time::Duration;

use mergus_contracts::{Text, Told, TraceId, displayed, text};

use crate::commands::catalog;

/// The interface of Mergus, as an edge holds it.
///
/// # Examples
///
/// ```
/// use mergus_runtime::{Interface, ListenError, Listening, Text};
///
/// /// The pieces for a host, on a computer where nothing may listen.
/// struct Pieces;
///
/// impl Interface for Pieces {
///     fn manifest(&self) -> Option<&[u8]> {
///         Some(b"{}")
///     }
///
///     fn listen(&self, _: Option<u16>, _: &str) -> Result<Box<dyn Listening>, ListenError> {
///         Err(ListenError::Failed(Text::verbatim("not here")))
///     }
/// }
///
/// assert_eq!(Pieces.manifest(), Some(&b"{}"[..]));
/// assert!(Pieces.listen(None, "start").is_err());
/// ```
pub trait Interface: Sync {
    /// The `ceyx.ui_manifest` document of its pieces, as its build wrote it; `None` when it has
    /// none (MG-REQ-1440).
    fn manifest(&self) -> Option<&[u8]>;

    /// Listens on 127.0.0.1 only, on `port` or on a free one that the system chooses, until
    /// [`Listening::stop`]. `stream` names the stream of its live events: another start has
    /// another, so that a page never takes an event of one for an event of the other
    /// (MG-REQ-1432.3).
    ///
    /// # Errors
    ///
    /// Fails with [`ListenError::InUse`] when another program has the port, and with
    /// [`ListenError::Failed`] when it cannot listen.
    fn listen(&self, port: Option<u16>, stream: &str) -> Result<Box<dyn Listening>, ListenError>;
}

/// Why nothing listens.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ListenError {
    /// Another program has the port.
    InUse,
    /// The system refused.
    Failed(Text),
}

impl Told for ListenError {
    fn text(&self) -> Text {
        match self {
            Self::InUse => text!("runtime-in-use"),
            Self::Failed(detail) => detail.clone(),
        }
    }
}

displayed!(ListenError);

/// A server that listens.
///
/// # Examples
///
/// ```
/// use std::sync::Mutex;
/// use std::time::Duration;
///
/// use mergus_runtime::{ActionRequest, Listening, LiveEvent, Offer, Served};
///
/// /// A server that keeps the names of what it tells, and that nobody visits.
/// #[derive(Default)]
/// struct Silent(Mutex<Vec<&'static str>>);
///
/// impl Listening for Silent {
///     fn address(&self) -> String {
///         "http://127.0.0.1:4173/".to_owned()
///     }
///     fn offer(&self, _: Offer) {}
///     fn withdraw(&self) {}
///     fn taken(&self) -> bool {
///         false
///     }
///     fn tell(&self, event: LiveEvent) {
///         self.0.lock().unwrap().push(event.name);
///     }
///     fn asked(&self, _: Duration) -> Option<ActionRequest> {
///         None
///     }
///     fn served(&self) -> Vec<Served> {
///         Vec::new()
///     }
///     fn stop(&self, _: Duration) {}
/// }
///
/// let server = Silent::default();
/// server.tell(LiveEvent { name: "resync", data: "{}".to_owned() });
/// assert_eq!(*server.0.lock().unwrap(), ["resync"]);
/// ```
pub trait Listening: Sync {
    /// Its address, with a `/` at its end and no token, such as `http://127.0.0.1:4173/`.
    fn address(&self) -> String;

    /// Gives `offer.session` to the first browser that brings `offer.token`, and to no other
    /// (MG-REQ-1431.1). It takes the place of the offer before it, whose token is worth nothing
    /// from now on; the sessions already open go on.
    fn offer(&self, offer: Offer);

    /// Makes the token last offered worth nothing, when it was not used in time.
    fn withdraw(&self);

    /// Whether the token last offered was used.
    fn taken(&self) -> bool;

    /// Tells `event` to every page that listens, and keeps it for one that comes back
    /// (MG-REQ-1432). It never waits for a page.
    fn tell(&self, event: LiveEvent);

    /// The next thing a page asks to do, waiting for it at most `wait`.
    fn asked(&self, wait: Duration) -> Option<ActionRequest>;

    /// The requests answered since the last call, for the log.
    fn served(&self) -> Vec<Served>;

    /// Accepts no more requests, ends the live events, and returns once every request that
    /// writes is answered, or after `wait` (MG-REQ-1430.4).
    fn stop(&self, wait: Duration);
}

/// What opens one session: two secrets, which are never shown but in the address.
#[derive(Clone, PartialEq, Eq)]
pub struct Offer {
    /// The token the address carries after `#`.
    pub token: String,
    /// The value of the cookie that the token is exchanged for.
    pub session: String,
}

impl fmt::Debug for Offer {
    /// Names the type only: neither secret is ever logged (MG-REQ-1431.6).
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Offer").finish_non_exhaustive()
    }
}

/// One live event of a project (MG-REQ-1432.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveEvent {
    /// `mergus_events` for a document of that contract, or one of the four of the server.
    pub name: &'static str,
    /// Its data: one line of JSON.
    pub data: String,
}

/// What a page can ask to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Action {
    /// `mergus run`, on the environment shown, of every model that is due.
    Run,
}

/// Who waits for the answer to an [`ActionRequest`].
pub type Asking = Box<dyn FnOnce(Result<String, Problem>) + Send>;

/// Something a page asks to do.
pub struct ActionRequest {
    /// What.
    pub action: Action,
    /// The trace of its request (MG-REQ-1458.1).
    pub trace: Option<TraceId>,
    /// Takes the `run_id` of what started, or why nothing did.
    pub answer: Asking,
}

/// Why something was not done, as an answer over HTTP says it (MG-REQ-1433.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Its `MG-####` code.
    pub code: String,
    /// The title of the code in the catalog.
    pub title: String,
    /// What happened.
    pub message: String,
    /// What to do about it.
    pub hint: String,
    /// The file and the line it is about, when it is about one.
    pub location: Option<String>,
    /// Whether Mergus itself failed: nothing the person asks another way would help.
    pub internal: bool,
}

impl Problem {
    /// The problem `code` of a request that is not what the action takes: what happened and
    /// what to do, in English, as `--json` says it (MG-REQ-1320.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_runtime::{Problem, Text};
    ///
    /// let told = Problem::of_request("MG-1301", &Text::verbatim("no"), &Text::verbatim("ask"));
    /// assert_eq!(told.title, "Invalid command line");
    /// assert!(!told.internal);
    /// ```
    #[must_use]
    pub fn of_request(code: &str, message: &Text, hint: &Text) -> Self {
        Self {
            code: code.to_owned(),
            title: catalog::title(code).unwrap_or_default(),
            message: message.to_string(),
            hint: hint.to_string(),
            location: None,
            internal: false,
        }
    }
}

/// A request answered, with no value of it (MG-REQ-1431.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    /// Its method.
    pub method: &'static str,
    /// The route it matched, never the path it asked for; `unknown` for none.
    pub route: &'static str,
    /// The status it was answered with.
    pub status: u16,
    /// How long it took to answer; a stream is answered when it starts.
    pub took: Duration,
    /// The trace it belongs to (MG-REQ-1458.1).
    pub trace: Option<TraceId>,
}
