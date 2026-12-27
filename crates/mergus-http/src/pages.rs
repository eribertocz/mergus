//! The files of the UI and those of its pieces, which hold no data and need no session
//! (MG-REQ-1431.2, MG-REQ-1456).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_SECURITY_POLICY, HeaderName, HeaderValue,
};
use axum::http::{HeaderMap, Response, StatusCode, Uri};
use serde::Deserialize;

use crate::headers::{FETCH_DEST, bare, only, typed};
use crate::server::Shared;

/// The manifest of the pieces, among the files of the UI.
pub(crate) const MANIFEST: &str = "ceyx.ui_manifest.json";

/// The page of the mini-host.
const INDEX: &str = "index.html";

/// The folder of the files of the pieces.
const PIECES: &str = "pieces/";

/// The files a host gives to every piece, such as its typefaces.
const HOST: &str = "_host/";

/// The policy of the page of the mini-host: it loads and calls only its own origin
/// (MG-REQ-1406, MG-REQ-1431.5).
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; \
     img-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; \
     frame-ancestors 'none'";

/// Who may read an answer from another origin.
const RESOURCE_POLICY: HeaderName = HeaderName::from_static("cross-origin-resource-policy");

/// The files of the UI by their path, and its pieces by their module and identifier.
pub(crate) struct Pages {
    files: BTreeMap<String, &'static [u8]>,
    pieces: BTreeMap<(String, String), Piece>,
}

/// What the server reads of the manifest.
#[derive(Deserialize)]
struct Manifest {
    module: String,
    pieces: Vec<Piece>,
}

/// One piece.
#[derive(Deserialize)]
struct Piece {
    id: String,
    /// The path of its document.
    document: String,
    files: Vec<Declared>,
}

/// One file of a piece.
#[derive(Deserialize)]
struct Declared {
    path: String,
    r#type: String,
}

impl Pages {
    /// The UI made of `files`. A manifest that cannot be read has no piece.
    pub(crate) fn new(files: BTreeMap<String, &'static [u8]>) -> Self {
        let manifest = files
            .get(MANIFEST)
            .and_then(|text| serde_json::from_slice::<Manifest>(text).ok());
        let pieces = manifest.map_or_else(BTreeMap::new, |Manifest { module, pieces }| {
            let keyed = |piece: Piece| ((module.clone(), piece.id.clone()), piece);
            pieces.into_iter().map(keyed).collect()
        });
        Self { files, pieces }
    }

    /// The manifest of the pieces, when there is one.
    pub(crate) fn manifest(&self) -> Option<&'static [u8]> {
        self.files.get(MANIFEST).copied()
    }
}

/// Answers with the file of the UI that `uri` names.
pub(crate) async fn ui(State(shared): State<Arc<Shared>>, uri: Uri) -> Response<Body> {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { INDEX } else { path };
    // A file of a piece has another policy, and one place only.
    let bytes = (!path.starts_with(PIECES))
        .then(|| shared.pages().files.get(path))
        .flatten();
    let Some(bytes) = bytes else {
        return bare(StatusCode::NOT_FOUND);
    };
    let mut response = typed(StatusCode::OK, media(path), *bytes);
    let headers = response.headers_mut();
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    // Another version of Mergus may have the same port tomorrow.
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Answers with a file of a piece and exactly the headers of the contract of the host
/// (MG-REQ-1456.1).
pub(crate) async fn piece(
    State(shared): State<Arc<Shared>>,
    Path((module, id, path)): Path<(String, String, String)>,
    request: HeaderMap,
) -> Response<Body> {
    let pages = shared.pages();
    let mount = format!("{}/pieces/{module}/{id}/", shared.origin());
    let Some(piece) = pages.pieces.get(&(module, id)) else {
        return bare(StatusCode::NOT_FOUND);
    };
    let declared = piece.files.iter().find(|file| file.path == path);
    let (kind, stored) = match declared {
        Some(file) => (file.r#type.as_str(), format!("{PIECES}{path}")),
        None if path.starts_with(HOST) => (media(&path), path.clone()),
        None => return bare(StatusCode::NOT_FOUND),
    };
    // The document of a piece is shown in a frame, never as a page of its own.
    let framed = only(&request, &FETCH_DEST) == Some("iframe");
    let bytes = pages.files.get(&stored);
    let (Some(bytes), true) = (bytes, path != piece.document || framed) else {
        return bare(StatusCode::NOT_FOUND);
    };
    let Ok(policy) = HeaderValue::from_str(&policy(&mount)) else {
        return bare(StatusCode::NOT_FOUND);
    };
    let mut response = typed(StatusCode::OK, kind, *bytes);
    let headers = response.headers_mut();
    headers.insert(CONTENT_SECURITY_POLICY, policy);
    headers.insert(RESOURCE_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(
        ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("null"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The policy of the files of the piece mounted at `mount`: it loads them and has no network.
fn policy(mount: &str) -> String {
    format!(
        "sandbox allow-scripts; default-src 'none'; script-src {mount}; style-src {mount}; \
         img-src {mount}; font-src {mount}; connect-src 'none'; worker-src 'none'; \
         frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'self'"
    )
}

/// The media type of the file at `path`, by its extension.
fn media(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::media;

    #[test]
    fn mg_req_1456_1_each_file_has_its_media_type() {
        for (path, kind) in [
            ("a/index.html", "text/html; charset=utf-8"),
            ("a.b.js", "text/javascript"),
            ("a.css", "text/css"),
            ("a.svg", "image/svg+xml"),
            ("a.json", "application/json"),
            ("a.woff2", "font/woff2"),
            ("a.other", "application/octet-stream"),
            ("svg", "application/octet-stream"),
        ] {
            assert_eq!(media(path), kind, "{path}");
        }
    }
}
