//! Who the server answers (MG-REQ-1431).

use crate::support::{SESSION, Site, TOKEN};

const CHANGES: &str = "X-Mergus-Request: 1\r\nContent-Type: application/json\r\n";

/// The status of `GET /api/v1/nothing`, which is 404 for who is let in.
fn read(site: &Site, headers: &str) -> u16 {
    site.ask("GET", "/api/v1/nothing", headers, "").status
}

#[test]
fn mg_req_1431_server_refuses_foreign_requests() {
    let site = Site::with_session();
    another_origin(&site);
    another_host(&site);
    no_session(&site);
    another_body(&site);
    assert!(site.listening.asked(std::time::Duration::ZERO).is_none());
}

/// Another origin, whoever has it, and another site or port that hides it.
fn another_origin(site: &Site) {
    let (cookie, port, host) = (site.cookie(), site.port, site.host());
    assert_eq!(read(site, &cookie), 404);
    let own = format!("{cookie}Origin: http://{host}\r\nSec-Fetch-Site: same-origin\r\n");
    assert_eq!(read(site, &own), 404);

    for origin in [
        "http://example.com".to_owned(),
        "null".to_owned(),
        format!("https://{host}"),
        format!("http://localhost:{port}"),
        "http://127.0.0.1:1".to_owned(),
        String::new(),
    ] {
        assert_eq!(
            read(site, &format!("{cookie}Origin: {origin}\r\n")),
            403,
            "{origin}"
        );
        let headers = format!("{cookie}{CHANGES}Origin: {origin}\r\n");
        let run = site.ask("POST", "/api/v1/actions/run", &headers, "{}");
        assert_eq!(run.status, 403, "{origin}");
    }
    let two = format!("{cookie}Origin: http://{host}\r\nOrigin: http://example.com\r\n");
    assert_eq!(read(site, &two), 403);
    for from in ["cross-site", "same-site", "other"] {
        assert_eq!(
            read(site, &format!("{cookie}Sec-Fetch-Site: {from}\r\n")),
            403,
            "{from}"
        );
    }
}

/// Another host, even for the files of the UI: its name leads here (DNS rebinding).
fn another_host(site: &Site) {
    let (port, own) = (site.port, site.host());
    for (host, path) in [
        (format!("example.com:{port}"), "/api/v1/nothing"),
        (format!("localhost:{port}"), "/"),
        ("127.0.0.1".to_owned(), "/"),
        (String::new(), "/"),
    ] {
        let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        assert_eq!(site.send(&request).status, 403, "{host}");
    }
    let absolute =
        format!("GET http://example.com/ HTTP/1.1\r\nHost: {own}\r\nConnection: close\r\n\r\n");
    assert_eq!(site.send(&absolute).status, 403);
}

/// No session, or one that was never opened, with no detail.
fn no_session(site: &Site) {
    let port = site.port;
    for headers in [
        String::new(),
        format!("Cookie: mergus_{port}=x\r\n"),
        format!("Cookie: mergus_{port}=\r\n"),
        format!("Cookie: mergus={SESSION}\r\n"),
        format!("Cookie: mergus_{port}={TOKEN}\r\n"),
    ] {
        let answer = site.ask("GET", "/api/v1/nothing", &headers, "");
        assert_eq!(
            (answer.status, answer.body.as_str()),
            (401, ""),
            "{headers}"
        );
        let run = site.ask(
            "POST",
            "/api/v1/actions/run",
            &format!("{headers}{CHANGES}"),
            "{}",
        );
        assert_eq!(run.status, 401, "{headers}");
    }
}

/// Another type of body, which a form of another page can send, or none; and no header.
fn another_body(site: &Site) {
    let cookie = site.cookie();
    for headers in [
        "X-Mergus-Request: 1\r\n",
        "X-Mergus-Request: 1\r\nContent-Type: text/plain\r\n",
        "X-Mergus-Request: 1\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        "Content-Type: application/json\r\n",
    ] {
        let run = site.ask(
            "POST",
            "/api/v1/actions/run",
            &format!("{cookie}{headers}"),
            "{}",
        );
        assert_eq!(run.status, 403, "{headers}");
        let body = format!("{{\"token\":\"{TOKEN}\"}}");
        assert_eq!(
            site.ask("POST", "/api/v1/session", headers, &body).status,
            403,
            "{headers}"
        );
    }
}

#[test]
fn mg_req_1431_1_a_token_opens_one_session() {
    let site = Site::new();
    assert_eq!(site.exchange(TOKEN).status, 401, "none was offered");
    site.offer(TOKEN, SESSION);
    assert!(!site.listening.taken());
    for wrong in ["", "0123456789abcdee", "0123456789abcdef0"] {
        assert_eq!(site.exchange(wrong).status, 401, "{wrong}");
    }
    // The longest body that is read: 64 KiB.
    assert_eq!(site.exchange(&"x".repeat(65_536 - 12)).status, 401);
    let answer = site.exchange(TOKEN);
    assert_eq!((answer.status, answer.body.as_str()), (204, ""));
    let cookie = answer.header("set-cookie").unwrap();
    let port = site.port;
    assert_eq!(
        cookie,
        format!("mergus_{port}={SESSION}; HttpOnly; SameSite=Strict; Path=/")
    );
    assert!(site.listening.taken());
    // Used, then expired: neither opens another.
    let used = site.exchange(TOKEN);
    assert_eq!((used.status, used.body.as_str()), (401, ""));
    site.offer("second", "other");
    assert!(!site.listening.taken());
    site.listening.withdraw();
    assert_eq!(site.exchange("second").status, 401);
    // The one before a new one is worth nothing, and the session already open goes on.
    site.offer("third", "other");
    site.offer("fourth", "another");
    assert_eq!(site.exchange("third").status, 401);
    assert_eq!(site.exchange("fourth").status, 204);
    assert_eq!(read(&site, &site.cookie()), 404);
}

#[test]
fn mg_req_1431_5_every_answer_is_hardened() {
    let site = Site::with_session();
    let cookie = site.cookie();
    for (path, headers, status) in [
        ("/", "", 200),
        ("/nothing", "", 404),
        ("/pieces/mergus/home/home-1a2b3c4d.js", "", 200),
        ("/", "Origin: http://example.com\r\n", 403),
        ("/api/v1/nothing", "", 401),
        ("/api/v1/nothing", &cookie, 404),
        ("/api/v1/session", &cookie, 405),
    ] {
        let answer = site.ask("GET", path, headers, "");
        assert_eq!(answer.status, status, "{path}");
        assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(answer.header("referrer-policy"), Some("no-referrer"));
        if path.starts_with("/api") {
            assert_eq!(answer.header("cache-control"), Some("no-store"), "{path}");
        }
        let shared = answer.header("access-control-allow-origin");
        assert_eq!(shared.is_some(), path.starts_with("/pieces"), "{path}");
    }
}

/// The log of the requests says no path, no token and no cookie: only what the server knows.
#[test]
fn mg_req_1431_6_the_log_holds_nothing_of_a_request() {
    let site = Site::with_session();
    let path = format!("/api/v1/{TOKEN}?token={TOKEN}");
    site.ask("BREW", &path, &site.cookie(), TOKEN);
    let served = site.listening.served();
    let told: Vec<_> = served
        .iter()
        .map(|served| (served.method, served.route, served.status))
        .collect();
    assert_eq!(
        told,
        [("POST", "/api/v1/session", 204), ("other", "unknown", 403)]
    );
    let known = ["GET", "HEAD", "PUT", "DELETE", "OPTIONS", "PATCH"];
    for method in known {
        site.ask(method, "/api", "", "");
    }
    // A file of the UI is no request of the log.
    site.ask("GET", "/", "", "");
    let told = site.listening.served();
    let methods: Vec<_> = told.iter().map(|served| served.method).collect();
    assert_eq!(methods, known);
    let text = format!("{served:?}");
    assert!(!text.contains(TOKEN) && !text.contains(SESSION), "{text}");
    assert!(site.listening.served().is_empty());
}
