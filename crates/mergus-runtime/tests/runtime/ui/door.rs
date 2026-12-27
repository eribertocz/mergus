//! The way in of `mergus ui`: the private page that the browser opens, and its token
//! (MG-REQ-1431).

use std::path::Path;

use mergus_ports::{ProcessCommand, Timestamp};

use super::machine::{Machine, PLACE, ROOT, START};

#[test]
fn mg_req_1431_7_the_browser_opens_a_private_page() {
    // A system that needs a screen has one.
    let machine = Machine::new(&[("DISPLAY", ":0"), ("MERGUS_SECRET", "hidden")]);
    machine.ui("ui", |site| {
        let started = machine.spawner.started();
        assert_eq!(started.len(), 1);
        let token = &site.offers()[0].0;
        let pages = machine.private("open-");
        assert_eq!(pages.len(), 1);
        let page = Path::new(ROOT).join(PLACE).join(&pages[0].0);
        // The address is in no argument, and no other variable of Mergus goes with it.
        assert_eq!(started[0], (opens(&page), None));
        let address = format!("url=http://127.0.0.1:4173/#{token}\"");
        assert!(pages[0].1.contains(&address), "{}", pages[0].1);
        // Once its token is used nothing leads there any more.
        site.take();
        machine.until(|| machine.private("open-").is_empty());
        false
    });
}

/// The command that opens `page` on this system.
fn opens(page: &Path) -> ProcessCommand {
    let (program, first) = if cfg!(target_os = "macos") {
        ("open", None)
    } else if cfg!(windows) {
        ("rundll32", Some("url.dll,FileProtocolHandler"))
    } else {
        ("xdg-open", None)
    };
    let page = page.display().to_string();
    ProcessCommand {
        program: program.to_owned(),
        args: first.map(str::to_owned).into_iter().chain([page]).collect(),
        env: vec![("DISPLAY".to_owned(), ":0".to_owned())],
        clear_env: true,
        current_dir: None,
    }
}

#[test]
fn mg_req_1431_1_a_token_is_worth_a_minute() {
    let machine = Machine::new(&[("DISPLAY", ":0")]);
    machine.ui("ui", |site| {
        machine.pass(59);
        assert!(!site.withdrawn());
        assert_eq!(machine.private("open-").len(), 1);
        machine.pass(1);
        assert!(site.withdrawn());
        assert!(machine.private("open-").is_empty());
        false
    });
}

/// The end of the server removes the page, whose token was never used.
#[test]
fn mg_req_1431_7_the_page_goes_with_its_server() {
    let machine = Machine::new(&[("DISPLAY", ":0")]);
    machine.ui("ui", |_| {
        assert_eq!(machine.private("open-").len(), 1);
        false
    });
    assert!(machine.private("open-").is_empty());
}

/// A server that was killed left a page, which the next removes once its minute is over: until
/// then it may be the page of another server.
#[test]
fn mg_req_1431_7_a_page_left_there_goes_after_its_minute() {
    let machine = Machine::new(&[]);
    // The first one marks the state of the project as that of this version.
    machine.ui("ui --no-open", |_| false);
    for (name, age) in [("old", 61), ("last", 60), ("new", 1)] {
        let page = format!("{PLACE}/open-{name}.html");
        machine.write(&page, "");
        let written = Timestamp::from_unix_nanos(START - age * 1_000_000_000);
        machine
            .files
            .set_modified(&Path::new(ROOT).join(page), written);
    }
    let done = machine.ui("ui --no-open", |_| false);
    assert_eq!(done.exit_code, 0, "{:?}", done.diagnostics);
    let left = machine.private("open-").into_iter().map(|(name, _)| name);
    assert_eq!(
        left.collect::<Vec<_>>(),
        ["open-last.html", "open-new.html"]
    );
}

/// Without a screen there is no browser to open; one that the person names has its own.
#[cfg(target_os = "linux")]
#[test]
fn mg_req_1430_1_without_a_browser_the_address_is_enough() {
    let without: [&[(&str, &str)]; 2] = [&[], &[("DISPLAY", "")]];
    for variables in without {
        let machine = Machine::new(variables);
        machine.ui("ui", |_| false);
        assert!(machine.spawner.started().is_empty(), "{variables:?}");
        assert_eq!(machine.site.said().len(), 1);
    }
    for name in ["WAYLAND_DISPLAY", "BROWSER"] {
        let machine = Machine::new(&[(name, "x")]);
        machine.ui("ui", |_| false);
        assert_eq!(machine.spawner.started().len(), 1, "{name}");
    }
}
