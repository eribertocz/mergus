//! Who is let in: the sessions, and the token that opens the next one (MG-REQ-1431.1).

use std::sync::{Mutex, MutexGuard, PoisonError};

use axum::http::HeaderMap;
use axum::http::header::COOKIE;
use mergus_runtime::Offer;
use subtle::ConstantTimeEq as _;

/// The sessions of one server.
pub(crate) struct Sessions {
    /// The name of the cookie, which has the port: a browser gives the cookies of 127.0.0.1 to
    /// every port, and two servers may serve at once (MG-REQ-1430.3).
    cookie: String,
    door: Mutex<Door>,
}

/// What opens the server.
#[derive(Default)]
struct Door {
    /// What the last token opens, until it is used.
    offer: Option<Offer>,
    /// Whether the last token was used.
    taken: bool,
    /// The sessions open, for as long as the server.
    open: Vec<String>,
}

impl Sessions {
    /// No session, on `port`.
    pub(crate) fn new(port: u16) -> Self {
        Self {
            cookie: format!("mergus_{port}"),
            door: Mutex::default(),
        }
    }

    /// Lets in who brings the token of `offer`, and no longer who brings the one before.
    pub(crate) fn offer(&self, offer: Option<Offer>) {
        let mut door = self.door();
        if offer.is_some() {
            door.taken = false;
        }
        door.offer = offer;
    }

    /// Whether the last token was used.
    pub(crate) fn taken(&self) -> bool {
        self.door().taken
    }

    /// The `Set-Cookie` of the session that `token` opens, once; `None` when it opens none.
    pub(crate) fn exchange(&self, token: &str) -> Option<String> {
        let mut door = self.door();
        let offer = door.offer.take_if(|offer| same(&offer.token, token))?;
        let set = format!(
            "{}={}; HttpOnly; SameSite=Strict; Path=/",
            self.cookie, offer.session
        );
        door.taken = true;
        door.open.push(offer.session);
        Some(set)
    }

    /// Whether the request of `headers` has the cookie of an open session.
    pub(crate) fn holds(&self, headers: &HeaderMap) -> bool {
        let door = self.door();
        headers
            .get_all(COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter(|(name, _)| *name == self.cookie)
            .any(|(_, value)| door.open.iter().any(|open| same(open, value)))
    }

    fn door(&self) -> MutexGuard<'_, Door> {
        self.door.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether two secrets are the same, in a time that does not say where they differ.
fn same(one: &str, other: &str) -> bool {
    one.as_bytes().ct_eq(other.as_bytes()).into()
}
