//! MG-REQ-0734: a run that finds the live lease of another command stops before any change
//! with `MG-0713`; a run that publishes removes its own lease.

use mergus_catalog::{Lease, LeaseFound};
use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::{ClockFaults, SimClock};

use super::publish::{lake, published, publishing, run_on};
use super::{START, work};

#[test]
fn mg_req_0734_run_stops_on_a_live_lease() {
    let Some((gold, database)) = lake("lease") else {
        return;
    };
    let files = publishing(&gold);
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let other = Lease {
        run_id: "f".repeat(32),
        command: "run".to_owned(),
        host: "elsewhere".to_owned(),
        project: "/elsewhere".to_owned(),
        pid: 9,
        acquired_at: Timestamp::from_unix_nanos(START),
        expires_at: Timestamp::from_unix_nanos(START + 120_000_000_000),
    };
    let catalog = crate::tests::store_of(&files);
    catalog.mark_state().unwrap();
    let version = catalog
        .write_lease(&clock, "prod", None, &other)
        .unwrap()
        .unwrap();
    let refused = run_on(&files, &database, 3, &["run"]);
    assert_eq!(refused.exit, 4, "{}", refused.stderr);
    assert!(refused.stderr.contains("MG-0713"), "{}", refused.stderr);
    assert!(
        refused.stderr.contains(&"f".repeat(32)),
        "{}",
        refused.stderr
    );
    assert!(refused.stderr.contains("elsewhere"), "{}", refused.stderr);
    assert!(published(&files).is_none());
    // Nothing was extracted or changed: the run lock of this run is gone too.
    assert!(
        !files.exists(&work("runs")).unwrap_or(false)
            || files.list_dir(&work("runs")).unwrap().is_empty()
    );
    assert!(catalog.remove_lease(&clock, "prod", &version).unwrap());
    let ran = run_on(&files, &database, 4, &["run"]);
    assert_eq!(ran.exit, 0, "{}", ran.stderr);
    assert!(published(&files).is_some());
    assert_eq!(
        catalog.read_lease(&clock, "prod").unwrap(),
        LeaseFound::Absent
    );
}
