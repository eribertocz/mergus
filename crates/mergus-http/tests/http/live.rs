//! The live events of a page (MG-REQ-1432).

use std::time::Duration;

use crate::support::Site;

#[test]
fn mg_req_1432_live_events_from_any_origin() {
    let site = Site::with_session();
    site.tell("incident", "{\"before\":0}");
    let mut page = site.stream("", "");
    let start = page.until(": open").to_owned();
    assert!(start.starts_with("HTTP/1.1 200"), "{start}");
    assert!(start.contains("content-type: text/event-stream"), "{start}");
    // Each of any name reaches every page, with an identifier of its own.
    let mut other = site.stream("", "");
    other.until(": open");
    site.tell("mergus_events", "{\"n\":1}");
    site.tell("project_changed", "{\"n\":2}");
    let text = page.until("{\"n\":2}\n\n").to_owned();
    assert!(
        text.contains("event: mergus_events\ndata: {\"n\":1}\n\n"),
        "{text}"
    );
    assert!(
        text.contains("event: project_changed\ndata: {\"n\":2}\n\n"),
        "{text}"
    );
    assert!(
        !text.contains("before"),
        "what was before is not told: {text}"
    );
    let (first, second) = (page.id_of("{\"n\":1}"), page.id_of("{\"n\":2}"));
    assert_ne!(first, second);
    assert_eq!(other.id_of("{\"n\":2}"), second);
    drop(page);
    comes_back(&site, &first, &second);
}

/// One that comes back gets what it missed after the events `first` or `second`, by the header
/// or by the parameter; the header is newer when there are both.
fn comes_back(site: &Site, first: &str, second: &str) {
    site.tell("published", "{\"n\":3}");
    let after = format!("?after={first}");
    let last = format!("Last-Event-ID: {second}\r\n");
    for (query, header, told) in [
        (after.as_str(), "", vec![2, 3]),
        ("", last.as_str(), vec![3]),
        (&after, &last, vec![3]),
    ] {
        let mut back = site.stream(query, header);
        let text = back.until("{\"n\":3}\n\n");
        let seen: Vec<i32> = (1..=3)
            .filter(|n| text.contains(&format!("{{\"n\":{n}}}")))
            .collect();
        assert_eq!(seen, told, "{query} {header}: {text}");
        assert!(!text.contains("resync"), "{text}");
    }

    // An identifier of another start, or of none, is not enough.
    for wrong in ["other-1", "start-99", "start-", "start--1", "x"] {
        let mut lost = site.stream(&format!("?after={wrong}"), "");
        lost.until("event: resync\ndata: {}\n\n");
    }
}

/// A page that opened its stream and got no event yet misses nothing when it comes back.
#[test]
fn mg_req_1432_3_a_page_knows_its_place_before_the_first_event() {
    let site = Site::with_session();
    let mut page = site.stream("", "");
    let text = page.until("id: start-0\n").to_owned();
    assert!(!text.contains("event:"), "{text}");
    drop(page);
    site.tell("incident", "{\"n\":1}");
    let mut back = site.stream("?after=start-0", "");
    let text = back.until("{\"n\":1}");
    assert!(!text.contains("resync"), "{text}");
}

#[test]
fn mg_req_1432_3_the_last_ten_thousand_are_kept() {
    let site = Site::with_session();
    for n in 1..=10_050 {
        site.tell("incident", &format!("{{\"n\":{n}}}"));
    }
    // A page that comes back gets them all at once: what it missed is not a delay of its own.
    let mut back = site.stream("?after=start-50", "");
    let text = back.until("{\"n\":10050}");
    assert!(!text.contains("resync") && text.contains("{\"n\":51}"));
    let mut late = site.stream("?after=start-49", "");
    let text = late.until("resync").to_owned();
    assert!(!text.contains("{\"n\":"), "{text}");
    // From there it goes on.
    let id = late.id_of("{}");
    assert_eq!(id, "start-10050");
}

#[test]
fn mg_req_1432_4_a_slow_page_is_closed_and_slows_nobody() {
    let site = Site::with_session();
    let mut slow = site.stream("", "");
    slow.until(": open");
    let mut quick = site.stream("", "");
    quick.until(": open");
    // More than the buffers of the system hold.
    let long = "x".repeat(20_000);
    for n in 1..=3_000 {
        site.tell("incident", &format!("{{\"n\":{n},\"long\":\"{long}\"}}"));
        if n % 100 == 0 {
            quick.until(&format!("{{\"n\":{n},"));
            quick.text.clear();
        }
    }
    let text = slow.read_end();
    assert!(!text.contains("{\"n\":3000,"), "it got everything");
    // The stream ended whole, after its last chunk.
    assert!(text.ends_with("\r\n0\r\n\r\n"));
}

#[test]
fn mg_req_1432_5_a_silent_stream_says_that_it_is_there() {
    let site = Site::with_session();
    let mut page = site.stream("", "");
    page.until(": here\n\n");
}

/// The stop of the server ends the streams, which would last for ever.
#[test]
fn mg_req_1430_4_the_stop_ends_the_streams() {
    let site = Site::with_session();
    let mut page = site.stream("", "");
    page.until(": open");
    site.listening.stop(Duration::from_secs(10));
    page.read_end();
}
