//! What every request passes before anything reads it (MG-REQ-1431), and what every answer gets
//! on its way out.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{HOST, ORIGIN};
use axum::http::{Method, Response, StatusCode};
use axum::middleware::Next;
use mergus_contracts::TraceId;
use mergus_runtime::Served;
use tokio::time::Instant;

use crate::headers::{FETCH_SITE, MERGUS_REQUEST, TRACEPARENT, bare, harden, is_json, only};
use crate::server::Shared;

/// The start of the paths of the API.
pub(crate) const API: &str = "/api/";

/// The start of the paths of the files of the pieces.
pub(crate) const PIECES: &str = "/pieces/";

/// Exchanges the token for a session.
pub(crate) const SESSION: &str = "/api/v1/session";

/// The live events.
pub(crate) const EVENTS: &str = "/api/v1/events";

/// Starts a run.
pub(crate) const RUN: &str = "/api/v1/actions/run";

/// The origin that a browser gives to a page in a sandbox.
const OPAQUE: &str = "null";

/// Lets `request` in or answers why not, and tells the log that it was served.
pub(crate) async fn pass(
    State(shared): State<Arc<Shared>>,
    request: Request,
    next: Next,
) -> Response<Body> {
    let start = Instant::now();
    let path = request.uri().path();
    let api = is_api(path);
    let route = route(path);
    let method = method(request.method());
    let trace = only(request.headers(), &TRACEPARENT).and_then(TraceId::parse);
    let mut response = match refused(&shared, &request) {
        Some(status) => bare(status),
        None => next.run(request).await,
    };
    harden(response.headers_mut(), api);
    if api {
        shared.served(Served {
            method,
            route,
            status: response.status().as_u16(),
            took: start.elapsed(),
            trace,
        });
    }
    response
}

/// Whether `path` is under `/api`, or is it.
fn is_api(path: &str) -> bool {
    path.starts_with(API) || path == "/api"
}

/// The route of `path`: a request never writes its own path to the log (MG-REQ-1431.6).
fn route(path: &str) -> &'static str {
    [SESSION, EVENTS, RUN]
        .into_iter()
        .find(|route| *route == path)
        .unwrap_or("unknown")
}

/// The name of `method`, which may be one that a request made up.
fn method(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        Method::PATCH => "PATCH",
        _ => "other",
    }
}

/// The status that refuses `request`; `None` when it goes on.
fn refused(shared: &Shared, request: &Request) -> Option<StatusCode> {
    let headers = request.headers();
    let path = request.uri().path();
    let reads = matches!(*request.method(), Method::GET | Method::HEAD);

    // MG-REQ-1431.3: a name that leads here is not this address, whoever owns the name.
    let addressed = request
        .uri()
        .authority()
        .map(|authority| authority.as_str());
    if only(headers, &HOST) != Some(shared.host())
        || addressed.is_some_and(|authority| authority != shared.host())
    {
        return Some(StatusCode::FORBIDDEN);
    }
    if headers.contains_key(ORIGIN) {
        let origin = only(headers, &ORIGIN);
        // MG-REQ-1456.2: a piece, whose origin is opaque, asks for its own files only.
        let piece = origin == Some(OPAQUE) && reads && path.starts_with(PIECES);
        if origin != Some(shared.origin()) && !piece {
            return Some(StatusCode::FORBIDDEN);
        }
    }
    if !is_api(path) {
        return None;
    }
    // Another port of 127.0.0.1 is the same site, so the browser sends it the cookie; what it
    // asks for without saying its origin, as an image, is refused here.
    if headers.contains_key(&FETCH_SITE)
        && !matches!(only(headers, &FETCH_SITE), Some("same-origin" | "none"))
    {
        return Some(StatusCode::FORBIDDEN);
    }
    let exchanges = path == SESSION && *request.method() == Method::POST;
    if !exchanges && !shared.sessions().holds(headers) {
        return Some(StatusCode::UNAUTHORIZED);
    }
    if !reads && !(headers.contains_key(&MERGUS_REQUEST) && is_json(headers)) {
        return Some(StatusCode::FORBIDDEN);
    }
    None
}
