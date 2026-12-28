//! Alerts not sent: retries, the reasons of `MG-1104`, the limits of one check, and the
//! events that wait for a later check (MG-REQ-1124.4, MG-REQ-1124.5).

use std::time::Duration;

use crate::alerts::common::alerts::{
    Bench, HOST, URL, failed_run, findings, kinds, pair, warning, webhook,
};
use mergus_ops::alerts::{AlertSecret, Findings, Webhook};
use mergus_ports::{Clock, Message, Operation, Place, PortError, PortName, sql};
use mergus_security::SecretString;

#[cfg(test)]
/// Runs a check of the failed run with `hook`.
fn check(bench: &Bench, hook: Option<&Webhook>) -> Vec<mergus_ops::alerts::AlertWarning> {
    bench.check("prod", findings(&failed_run(), 1, 10), hook)
}

#[test]
fn mg_req_1124_5xx_is_tried_twice_again() {
    let bench = Bench::new("alerts-5xx", 3);
    bench.answer(vec![Ok(503), Ok(503), Ok(503)]);
    let before = bench.clock.monotonic().elapsed();
    let warnings = check(&bench, Some(&webhook(URL, None)));
    assert_eq!(warnings, [warning("status 503", HOST)]);
    assert_eq!(warnings[0].code(), "MG-1104");
    assert_eq!(
        warnings[0].message(),
        "an alert could not be sent to `hooks.example.com`: status 503"
    );
    assert_eq!(bench.requests().len(), 3);
    // After 1 and 2 seconds.
    assert_eq!(
        bench.clock.monotonic().elapsed() - before,
        Duration::from_secs(3)
    );
}

#[test]
fn mg_req_1124_timeouts_and_statuses() {
    let bench = Bench::new("alerts-reasons", 3);
    let hook = webhook(URL, None);
    // A connection error and a timeout are tried again; a redirect or a 4xx is not.
    let timed_out = PortError::TimedOut {
        place: Place::new(
            PortName::Network,
            Operation::SendRequestTo,
            "hooks.example.com",
        ),
        after: Some(Duration::from_secs(10)),
    };
    let lost = PortError::Failed(Message::said("refused"));
    bench.answer(vec![Err(lost.clone()), Err(lost), Err(timed_out)]);
    assert_eq!(check(&bench, Some(&hook)), [warning("timeout", HOST)]);
    assert_eq!(bench.requests().len(), 3);
    bench.answer(vec![Ok(302)]);
    assert_eq!(check(&bench, Some(&hook)), [warning("redirect", HOST)]);
    assert_eq!(bench.requests().len(), 1);
    bench.answer(vec![Ok(404)]);
    assert_eq!(check(&bench, Some(&hook)), [warning("status 404", HOST)]);
    assert_eq!(bench.requests().len(), 1);
}

#[test]
fn mg_req_1124_never_unsigned_nor_to_plain_http() {
    let bench = Bench::new("alerts-secrets", 3);
    let unresolved_url = Webhook {
        url: AlertSecret::Unresolved,
        signing_key: None,
    };
    assert_eq!(
        check(&bench, Some(&unresolved_url)),
        [warning("secret not resolved", None)]
    );
    // The URL is valid: its host is named.
    let unresolved_key = Webhook {
        url: AlertSecret::Resolved(SecretString::from(URL)),
        signing_key: Some(AlertSecret::Unresolved),
    };
    assert_eq!(
        check(&bench, Some(&unresolved_key)),
        [warning("secret not resolved", HOST)]
    );
    let plain = webhook("http://hooks.example.com/mergus", None);
    assert_eq!(check(&bench, Some(&plain)), [warning("not https", HOST)]);
    assert_eq!(bench.requests().len(), 0);
}

#[test]
fn mg_req_1124_events_wait_for_a_later_check() {
    let bench = Bench::new("alerts-later", 3);
    // Without `[alerts]`, the incident is recorded and sent nowhere.
    assert_eq!(check(&bench, None), []);
    assert_eq!(bench.requests().len(), 0);
    assert_eq!(bench.rows(&sql!("SELECT recipients FROM alerts")), ["[]"]);
    // The next check sends it, once.
    assert_eq!(check(&bench, Some(&webhook(URL, None))), []);
    assert_eq!(kinds(&bench.sent()), [pair("run_failed", "opened")]);
    assert_eq!(check(&bench, Some(&webhook(URL, None))), []);
    assert_eq!(bench.requests().len(), 0);
}

#[test]
fn mg_req_1124_events_older_than_a_day_are_not_sent() {
    let bench = Bench::new("alerts-old", 3);
    check(&bench, None);
    bench.clock.advance(Duration::from_secs(24 * 3_600));
    bench.check("prod", Findings::default(), Some(&webhook(URL, None)));
    assert_eq!(bench.requests().len(), 0);
}

#[test]
fn mg_req_1124_one_check_sends_for_30_seconds_in_all() {
    // Two events wait. The first times out three times: 10 s, a pause of 1 s, 10 s, a pause
    // of 2 s, then only 7 s are left for its third attempt, and none for the second event.
    let bench = Bench::new("alerts-budget", 3);
    check(&bench, None);
    let mut other = failed_run();
    other.lines[0].1["model"] = "silver.customers".into();
    bench.check("prod", findings(&other, 1, 10), None);
    let timed_out = || {
        Err(PortError::TimedOut {
            place: Place::new(
                PortName::Network,
                Operation::SendRequestTo,
                "hooks.example.com",
            ),
            after: Some(Duration::from_secs(10)),
        })
    };
    bench.answer(vec![timed_out(), timed_out(), timed_out()]);
    let before = bench.clock.monotonic().elapsed();
    let warnings = bench.check("prod", Findings::default(), Some(&webhook(URL, None)));
    assert_eq!(warnings, [warning("timeout", HOST)]);
    assert_eq!(bench.requests().len(), 3);
    let seconds = Duration::from_secs;
    assert_eq!(
        *bench.receiver.timeouts.lock().unwrap(),
        [seconds(10), seconds(10), seconds(7)]
    );
    assert_eq!(bench.clock.monotonic().elapsed() - before, seconds(30));
    assert_eq!(
        bench.rows(&sql!("SELECT recipients FROM alerts")),
        ["[]", "[]"]
    );
}
