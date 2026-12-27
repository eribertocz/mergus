//! The download of a file of a release over the `Network` port.

use std::time::Duration;

use crate::{HttpRequest, Message, Network, Said, message};

/// How long one request of a download may take.
const TIMEOUT: Duration = Duration::from_secs(600);

/// How many redirects a download follows: a release file is served by another host.
const REDIRECTS: usize = 5;

/// Why a file could not be downloaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undownloaded {
    /// The host that did not give it.
    pub host: String,
    /// What went wrong.
    pub detail: Said,
}

impl Undownloaded {
    /// What a person reads of the error.
    #[must_use]
    pub fn message(self) -> Message {
        let Self { host, detail } = self;
        message!("ports-could-not-reach", host, detail)
    }
}

/// The body of `url`, following up to five redirects, over HTTPS only.
///
/// # Errors
///
/// Fails with [`Undownloaded`], naming the host that could not be reached or did not give the
/// file.
pub fn download(network: &dyn Network, url: &str) -> Result<Vec<u8>, Undownloaded> {
    let mut url = url.to_owned();
    for _ in 0..=REDIRECTS {
        let request = HttpRequest {
            method: "GET".to_owned(),
            url: url.clone(),
            headers: vec![("User-Agent".to_owned(), "mergus".to_owned())],
            body: Vec::new(),
        };
        let unreachable = |detail: Said| Undownloaded {
            host: host_of(&url),
            detail,
        };
        let response = network
            .http_within(&request, TIMEOUT)
            .map_err(|error| unreachable(error.message().into()))?;
        let location = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("location"))
            .map(|(_, value)| value.clone());
        match (response.status, location) {
            (200, _) => return Ok(response.body),
            (300..=399, Some(next)) if next.starts_with("https://") => url = next,
            (status, _) => {
                return Err(unreachable(
                    message!("ports-why-answered", status = status.to_string()).into(),
                ));
            }
        }
    }
    Err(Undownloaded {
        host: host_of(&url),
        detail: message!("ports-why-redirects").into(),
    })
}

/// The host of `url`, an address that starts with `https://`.
#[must_use]
pub fn host_of(url: &str) -> String {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    rest.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .collect()
}
