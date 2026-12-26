//! What a page can ask of the API, once [`crate::gate`] let it in.

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{RawQuery, State};
use axum::http::header::{HeaderName, HeaderValue, SET_COOKIE};
use axum::http::{HeaderMap, Response, StatusCode};
use mergus_contracts::TraceId;
use mergus_runtime::{Action, ActionRequest, Problem};
use serde_json::json;
use tokio::sync::oneshot;

use crate::body::{read_run, read_session};
use crate::events;
use crate::headers::{JSON, TRACEPARENT, bare, only, typed};
use crate::server::Shared;

/// The last event a page got, which a browser gives again (MG-REQ-1432.3).
const LAST_EVENT_ID: HeaderName = HeaderName::from_static("last-event-id");

/// Exchanges a token for the cookie of a session (MG-REQ-1431.1).
pub(crate) async fn session(State(shared): State<Arc<Shared>>, body: Bytes) -> Response<Body> {
    let set = read_session(&body).and_then(|token| shared.sessions().exchange(&token));
    let cookie = set.and_then(|set| HeaderValue::from_str(&set).ok());
    let Some(mut cookie) = cookie else {
        return bare(StatusCode::UNAUTHORIZED);
    };
    cookie.set_sensitive(true);
    let mut response = bare(StatusCode::NO_CONTENT);
    response.headers_mut().insert(SET_COOKIE, cookie);
    response
}

/// The parameter with the last event a page got. An identifier of an event has no character that
/// an address escapes.
const AFTER: &str = "after=";

/// The live events (MG-REQ-1432).
pub(crate) async fn live(
    State(shared): State<Arc<Shared>>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response<Body> {
    // A browser that reconnects asks for the same address again, whose `after` is older.
    let last = only(&headers, &LAST_EVENT_ID);
    let query = query.unwrap_or_default();
    let mut parameters = query.split('&');
    let after = last.or_else(|| parameters.find_map(|one| one.strip_prefix(AFTER)));
    let body = Body::from_stream(events::stream(shared, after));
    typed(StatusCode::OK, "text/event-stream", body)
}

/// Starts a run of its own process, as the person who started the server (MG-REQ-1409), and
/// answers with its `run_id`.
pub(crate) async fn run(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !read_run(&body) {
        let options = Problem {
            code: "MG-1301".to_owned(),
            title: "Invalid command line".to_owned(),
            message: "the body of this action is not the empty object".to_owned(),
            hint: "Send `{}`: a run started here takes no option.".to_owned(),
            location: None,
            internal: false,
        };
        return refusal(StatusCode::BAD_REQUEST, &options);
    }
    let (sender, receiver) = oneshot::channel();
    let answer = move |answered| {
        // A page that went away needs no answer; its run goes on.
        let _ = sender.send(answered);
    };
    shared.ask(ActionRequest {
        action: Action::Run,
        trace: only(&headers, &TRACEPARENT).and_then(TraceId::parse),
        answer: Box::new(answer),
    });
    match receiver.await {
        Ok(Ok(run_id)) => {
            let body = json!({ "run_id": run_id }).to_string();
            typed(StatusCode::ACCEPTED, JSON, body)
        }
        Ok(Err(problem)) if problem.internal => {
            refusal(StatusCode::INTERNAL_SERVER_ERROR, &problem)
        }
        Ok(Err(problem)) => refusal(StatusCode::CONFLICT, &problem),
        // The command ended before it answered.
        Err(_) => bare(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// An error, as MG-REQ-1433.3 writes one.
fn refusal(status: StatusCode, problem: &Problem) -> Response<Body> {
    let body = json!({
        "type": "about:blank",
        "title": problem.title,
        "status": status.as_u16(),
        "code": problem.code,
        "message": problem.message,
        "hint": problem.hint,
        "location": problem.location,
    });
    typed(status, "application/problem+json", body.to_string())
}
