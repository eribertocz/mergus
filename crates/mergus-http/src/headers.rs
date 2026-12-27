//! The headers that the server reads and writes, and what each answer always carries.

use axum::body::Body;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_TYPE, HeaderName, HeaderValue, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, Response, StatusCode};

/// What a request that changes something carries, which no page of another origin can send
/// without being asked first (MG-REQ-1431.4).
pub(crate) const MERGUS_REQUEST: HeaderName = HeaderName::from_static("x-mergus-request");

/// Where a browser says the request comes from.
pub(crate) const FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");

/// Where a browser says the answer goes.
pub(crate) const FETCH_DEST: HeaderName = HeaderName::from_static("sec-fetch-dest");

/// The trace a request belongs to (MG-REQ-1458.1).
pub(crate) const TRACEPARENT: HeaderName = HeaderName::from_static("traceparent");

/// The media type of the bodies.
pub(crate) const JSON: &str = "application/json";

/// The only value of the header `name`; `None` without one, with more than one, or with one
/// that is not text.
pub(crate) fn only<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then(|| value.to_str().ok())?
}

/// Whether the body is JSON, by its declared type: `application/json`, with parameters or not.
pub(crate) fn is_json(headers: &HeaderMap) -> bool {
    let declared = only(headers, &CONTENT_TYPE).unwrap_or_default();
    let essence = declared.split(';').next().unwrap_or_default().trim();
    essence.eq_ignore_ascii_case(JSON)
}

/// Adds to `headers` what every answer has, and to those of the API, whose `path` it is, that
/// nothing keeps them (MG-REQ-1431.5).
pub(crate) fn harden(headers: &mut HeaderMap, api: bool) {
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    if api {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
}

/// An answer that says nothing but its `status`.
pub(crate) fn bare(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    response
}

/// The answer `body`, of the media type `kind`.
pub(crate) fn typed(status: StatusCode, kind: &str, body: impl Into<Body>) -> Response<Body> {
    let mut response = Response::new(body.into());
    *response.status_mut() = status;
    if let Ok(kind) = HeaderValue::from_str(kind) {
        response.headers_mut().insert(CONTENT_TYPE, kind);
    }
    response
}
