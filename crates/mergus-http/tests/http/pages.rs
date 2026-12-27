//! The files that the server gives, and what they may do in a browser (MG-REQ-1406,
//! MG-REQ-1456).

use crate::support::{FILES, Site};

#[test]
fn mg_req_1406_ui_offline_and_strict_csp() {
    let site = Site::new();
    // They hold no data and need no session (MG-REQ-1431.2).
    for (path, kind) in [
        ("/", "text/html; charset=utf-8"),
        ("/index.html", "text/html; charset=utf-8"),
        ("/page-1a2b3c4d.css", "text/css"),
        ("/ceyx.ui_manifest.json", "application/json"),
        ("/_host/fonts-1a2b3c4d.woff2", "font/woff2"),
    ] {
        let answer = site.ask("GET", path, "", "");
        assert_eq!(answer.status, 200, "{path}");
        assert_eq!(answer.header("content-type"), Some(kind), "{path}");
        let name = if path == "/" {
            "index.html"
        } else {
            &path[1..]
        };
        let (_, bytes) = FILES.iter().find(|(file, _)| *file == name).unwrap();
        assert_eq!(answer.body.as_bytes(), *bytes, "{path}");
        let policy = answer.header("content-security-policy").unwrap();
        let mut parts = policy.split("; ");
        assert_eq!(parts.next(), Some("default-src 'none'"));
        // From its own origin or from nowhere.
        for part in parts {
            let (_, sources) = part.split_once(' ').unwrap();
            assert!(["'self'", "'none'"].contains(&sources), "{part}");
        }
    }
    for path in [
        "/nothing",
        "/../Cargo.toml",
        "/pieces/home/index.html",
        "//index.html/x",
    ] {
        assert_eq!(site.ask("GET", path, "", "").status, 404, "{path}");
    }
    let head = site.ask("HEAD", "/", "", "");
    assert_eq!((head.status, head.body.as_str()), (200, ""));
    assert_eq!(site.ask("POST", "/", "", "").status, 405);
}

#[test]
fn mg_req_1456_pieces_served_under_the_restrictions_of_ceyx() {
    let site = Site::new();
    let mount = format!("http://{}/pieces/mergus/home/", site.host());
    let policy = format!(
        "sandbox allow-scripts; default-src 'none'; script-src {mount}; style-src {mount}; \
         img-src {mount}; font-src {mount}; connect-src 'none'; worker-src 'none'; \
         frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'self'"
    );
    let frame = "Sec-Fetch-Dest: iframe\r\n";
    for (path, headers, kind) in [
        ("home/index.html", frame, "text/html; charset=utf-8"),
        ("home-1a2b3c4d.js", "Origin: null\r\n", "text/javascript"),
        (
            "_host/fonts-1a2b3c4d.woff2",
            "Origin: null\r\n",
            "font/woff2",
        ),
    ] {
        let answer = site.ask("GET", &format!("/pieces/mergus/home/{path}"), headers, "");
        assert_eq!(answer.status, 200, "{path}");
        for (name, value) in [
            ("content-type", kind),
            ("content-security-policy", &policy),
            ("cross-origin-resource-policy", "same-origin"),
            ("x-content-type-options", "nosniff"),
            ("access-control-allow-origin", "null"),
            ("cache-control", "no-store"),
            ("referrer-policy", "no-referrer"),
        ] {
            assert_eq!(answer.header(name), Some(value), "{path}: {name}");
        }
    }
    refused_files(&site, frame);
}

/// What is not a file of a piece, asked for with the headers `frame`.
fn refused_files(site: &Site, frame: &str) {
    for (path, headers) in [
        // The document of a piece is a frame, never a page.
        ("/pieces/mergus/home/home/index.html", ""),
        (
            "/pieces/mergus/home/home/index.html",
            "Sec-Fetch-Dest: document\r\n",
        ),
        // Only what the manifest names.
        ("/pieces/mergus/home/secret-1a2b3c4d.js", frame),
        ("/pieces/mergus/home/page-1a2b3c4d.css", frame),
        ("/pieces/mergus/home/_host/../index.html", frame),
        ("/pieces/mergus/home/_host/%2e%2e/index.html", frame),
        ("/pieces/mergus/other/home-1a2b3c4d.js", frame),
        ("/pieces/ceyx/home/home-1a2b3c4d.js", frame),
    ] {
        assert_eq!(site.ask("GET", path, headers, "").status, 404, "{path}");
    }
    // The origin `null` asks for these files and for nothing else.
    for (method, path) in [
        ("GET", "/"),
        ("POST", "/pieces/mergus/home/home-1a2b3c4d.js"),
        ("GET", "/api/v1/events"),
    ] {
        let answer = site.ask(method, path, "Origin: null\r\n", "");
        assert_eq!(answer.status, 403, "{method} {path}");
        assert_eq!(answer.header("access-control-allow-origin"), None);
    }
}

#[test]
fn mg_req_1436_the_embedded_ui_is_served() {
    use mergus_runtime::Interface as _;
    let server = mergus_http::Server::embedded();
    let manifest = mergus_http::file("ceyx.ui_manifest.json").map(|file| file.bytes);
    assert_eq!(server.manifest(), manifest);
    let server = mergus_http::Server::with(FILES.map(|(path, bytes)| (path.to_owned(), bytes)));
    let (_, manifest) = FILES[2];
    assert_eq!(server.manifest(), Some(manifest));
}
