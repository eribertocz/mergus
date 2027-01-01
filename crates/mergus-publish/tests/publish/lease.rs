//! MG-REQ-0734: one publisher at a time, through the lease `envs/<environment>/.lease`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_catalog::{CatalogStore, LeaseFound};
use mergus_ports::{FileSystem, Timestamp};
use mergus_publish::{
    LEASE_HELD, LEASE_LOST, LeaseError, PointerLease, Taker, acquire, forget_leases, is_leased,
    live_for_reader, say_lease,
};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};

const GOLD: &str = "/gold";
const START: i128 = 1_800_000_000_000_000_000;

#[cfg(test)]
fn clock() -> SimClock {
    SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default())
}

#[cfg(test)]
fn taker(run_id: &str, host: &str) -> Taker {
    Taker {
        run_id: run_id.to_owned(),
        command: "run".to_owned(),
        host: host.to_owned(),
        project: PathBuf::from("/project"),
        work: PathBuf::from("/work"),
        pid: 77,
    }
}

#[cfg(test)]
fn store(files: &SimFileSystem) -> CatalogStore<'_> {
    CatalogStore::local(files, Path::new(GOLD))
}

#[cfg(test)]
fn lease_path() -> PathBuf {
    Path::new(GOLD).join("catalog/envs/prod/.lease")
}

// size: two publishers on one lease, turn by turn
#[test]
fn mg_req_0734_single_publisher_lease() {
    let files = SimFileSystem::new();
    let clock = clock();
    let first = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("a1", "alpha"),
    )
    .unwrap();
    let document: serde_json::Value =
        serde_json::from_slice(&files.read(&lease_path()).unwrap()).unwrap();
    assert_eq!(
        document,
        serde_json::json!({
            "acquired_at": "2027-01-15T08:00:00.000Z",
            "command": "run",
            "expires_at": "2027-01-15T08:02:00.000Z",
            "host": "alpha",
            "pid": 77,
            "project": "/project",
            "run_id": "a1",
        })
    );
    // A second command finds the live lease and stops before any change.
    let refused = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("b2", "beta"),
    );
    let Err(error @ LeaseError::Held { .. }) = refused else {
        panic!("taken twice");
    };
    assert_eq!(error.code(), Some(LEASE_HELD));
    let message = error.to_string();
    for part in ["a1", "`run`", "`alpha`", "2027-01-15T08:02:00.000Z"] {
        assert!(message.contains(part), "{message}");
    }
    // Renewals move `expires_at`; `acquired_at` stays.
    clock.advance(Duration::from_secs(30));
    first.renew().unwrap();
    first.renew_before_move().unwrap();
    let renewed: serde_json::Value =
        serde_json::from_slice(&files.read(&lease_path()).unwrap()).unwrap();
    assert_eq!(renewed["expires_at"], "2027-01-15T08:02:30.000Z");
    assert_eq!(renewed["acquired_at"], "2027-01-15T08:00:00.000Z");
    // The finalizer removes it while it holds the version it wrote last.
    first.release().unwrap();
    drop(first);
    assert!(!files.exists(&lease_path()).unwrap());
    // Other environments have their own lease.
    let staging = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "staging",
        taker("c3", "beta"),
    );
    assert!(staging.is_ok());
}

#[test]
fn mg_req_0734_a_lost_lease_publishes_nothing() {
    let files = SimFileSystem::new();
    let clock = clock();
    let held = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("a1", "alpha"),
    )
    .unwrap();
    // Another writer replaced it: the next renewal is refused and the lease is lost.
    let LeaseFound::Held(_, version) = store(&files).read_lease(&clock, "prod").unwrap() else {
        panic!("no lease");
    };
    let mut other = match store(&files).read_lease(&clock, "prod").unwrap() {
        LeaseFound::Held(lease, _) => lease,
        _ => panic!("no lease"),
    };
    other.run_id = "z9".to_owned();
    store(&files)
        .write_lease(&clock, "prod", Some(&version), &other)
        .unwrap()
        .unwrap();
    let lost = held.renew_before_move().unwrap_err();
    assert_eq!(lost.code(), Some(LEASE_LOST));
    assert_eq!(LEASE_LOST, "MG-0714");
    assert!(held.renew().is_err());
    // The finalizer leaves the other writer's lease.
    held.release().unwrap();
    drop(held);
    assert!(files.exists(&lease_path()).unwrap());
}

#[test]
fn mg_req_0734_a_lease_unrenewed_for_90_seconds_is_lost() {
    let files = SimFileSystem::new();
    let clock = clock();
    let held = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("a1", "alpha"),
    )
    .unwrap();
    clock.advance(Duration::from_secs(89));
    held.renew().unwrap();
    // No renewal for 90 seconds: lost, though nothing replaced it and a write would succeed.
    clock.advance(Duration::from_secs(90));
    let before = files.read(&lease_path()).unwrap();
    let lost = held.renew_before_move().unwrap_err();
    assert_eq!(lost.code(), Some(LEASE_LOST));
    assert!(matches!(held.renew(), Err(LeaseError::Lost { .. })));
    assert_eq!(
        files.read(&lease_path()).unwrap(),
        before,
        "written once lost"
    );
    // Its finalizer, handed the lease, removes it while it holds the version it wrote last.
    let detached = held.detach();
    assert!(files.exists(&lease_path()).unwrap());
    detached.release(&store(&files), &clock).unwrap();
    assert!(!files.exists(&lease_path()).unwrap());
}

#[test]
fn mg_req_0734_dead_leases_are_taken() {
    let files = SimFileSystem::new();
    let clock = clock();
    // Same host and project, and the run lock of its run exists and can be taken: dead.
    let dead = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("a1", "alpha"),
    )
    .unwrap();
    std::mem::forget(dead);
    files.create_dir_all(Path::new("/work/runs")).unwrap();
    files.write(Path::new("/work/runs/a1.lock"), b"").unwrap();
    let reader = taker("reader", "alpha");
    let found = store(&files).read_lease(&clock, "prod").unwrap();
    assert!(live_for_reader(&files, &reader, &found, clock_now(&clock)).is_none());
    let _b2 = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("b2", "alpha"),
    )
    .unwrap();
    // Held by a live run of the same host: the lock cannot be taken.
    let lock = files
        .lock(Path::new("/work/runs/b2.lock"))
        .unwrap()
        .unwrap();
    let found = store(&files).read_lease(&clock, "prod").unwrap();
    assert!(live_for_reader(&files, &reader, &found, clock_now(&clock)).is_some());
    let refused = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("c3", "alpha"),
    );
    assert!(matches!(refused, Err(LeaseError::Held { .. })));
    drop(lock);
}

// size: one lease that expires, and each taker of it, in order
#[test]
fn mg_req_0734_expired_leases_wait_before_they_are_taken() {
    let files = SimFileSystem::new();
    let clock = clock();
    let gone = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("a1", "alpha"),
    )
    .unwrap();
    std::mem::forget(gone);
    // Another machine: only the clock test applies. Not yet expired: live.
    clock.advance(Duration::from_secs(100));
    let beta = taker("b2", "beta");
    assert!(matches!(
        acquire(
            store(&files),
            (&files, &|_| false),
            &clock,
            "prod",
            beta.clone()
        ),
        Err(LeaseError::Held { .. })
    ));
    // Past `expires_at`: a reader still counts it live within 90 seconds.
    clock.advance(Duration::from_secs(30));
    let found = store(&files).read_lease(&clock, "prod").unwrap();
    assert!(live_for_reader(&files, &beta, &found, clock_now(&clock)).is_some());
    // A taker waits 90 seconds, finds the same version and takes it.
    let before = clock_now(&clock);
    let _beta = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        beta.clone(),
    )
    .unwrap();
    assert_eq!(
        clock_now(&clock).unix_nanos() - before.unix_nanos(),
        90_000_000_000
    );
    let found = store(&files).read_lease(&clock, "prod").unwrap();
    let LeaseFound::Held(lease, _) = found else {
        panic!("no lease");
    };
    assert_eq!(lease.run_id, "b2");
    // More than 90 seconds past `expires_at`: readers count it dead.
    clock.advance(Duration::from_secs(211));
    let found = store(&files).read_lease(&clock, "prod").unwrap();
    assert!(live_for_reader(&files, &taker("r", "gamma"), &found, clock_now(&clock)).is_none());
}

#[cfg(test)]
fn clock_now(clock: &SimClock) -> Timestamp {
    mergus_ports::Clock::now(clock)
}

/// The run lock of another machine, or of another project, proves nothing.
#[test]
fn mg_req_0734_4_only_a_lock_of_this_machine_and_project_proves_a_lease_dead() {
    let files = SimFileSystem::new();
    let clock = clock();
    let held = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("a1", "alpha"),
    )
    .unwrap();
    let mut other = taker("reader", "alpha");
    other.project = PathBuf::from("/other");
    for reader in [taker("reader", "beta"), other] {
        let runs = reader.project.join("work/runs");
        files.create_dir_all(&runs).unwrap();
        files.write(&runs.join("a1.lock"), b"").unwrap();
        let found = store(&files).read_lease(&clock, "prod").unwrap();
        assert!(live_for_reader(&files, &reader, &found, clock_now(&clock)).is_some());
    }
    drop(held);
}

/// A renewal that cannot write is tried again later; the last one before the pointer moves must
/// write.
#[test]
fn mg_req_0734_3_only_the_renewal_before_the_move_must_write() {
    let files = SimFileSystem::new();
    let clock = clock();
    let held = acquire(
        store(&files),
        (&files, &|_| false),
        &clock,
        "prod",
        taker("a1", "alpha"),
    )
    .unwrap();
    let lock = Path::new(GOLD).join("catalog/envs/prod/.latest.lock");
    let busy = files.lock(&lock).unwrap().unwrap();
    held.renew().unwrap();
    assert!(matches!(
        held.renew_before_move(),
        Err(LeaseError::Lost { .. })
    ));
    drop(busy);
}

#[test]
fn mg_req_0734_2_a_command_that_ends_early_leaves_no_lease() {
    let files = SimFileSystem::new();
    let clock = clock();
    let taker = taker("a1", "alpha");
    let held = acquire(store(&files), (&files, &|_| false), &clock, "prod", taker).unwrap();
    assert!(files.exists(&lease_path()).unwrap());
    drop(held);
    assert!(!files.exists(&lease_path()).unwrap());
}

/// What a run says of its leases tells whether one still names it, however it is stored.
#[test]
fn mg_req_0734_4_a_run_is_leased_while_a_lease_it_said_names_it() {
    let files = SimFileSystem::new();
    let clock = clock();
    let (work, runs) = (Path::new("/work"), Path::new("/work/runs"));
    files.create_dir_all(runs).unwrap();
    assert!(!is_leased(&files, runs, "a1").unwrap());
    assert_eq!(store(&files).lease_file("prod"), Some(lease_path()));
    for lease in [
        lease_path(),
        Path::new(GOLD).join("catalog/envs/dev/.lease"),
    ] {
        say_lease(&files, work, "a1", &lease).unwrap();
    }
    assert!(!is_leased(&files, runs, "a1").unwrap());
    let take = |run_id| {
        let dead = |_: &str| false;
        acquire(
            store(&files),
            (&files, &dead),
            &clock,
            "prod",
            taker(run_id, "alpha"),
        )
        .unwrap()
    };
    let held = take("a1");
    assert!(is_leased(&files, runs, "a1").unwrap());
    held.release().unwrap();
    let other = take("b2");
    assert!(!is_leased(&files, runs, "a1").unwrap());
    other.release().unwrap();

    // One that cannot be read may name it.
    files.create_dir_all(&lease_path()).unwrap();
    assert!(is_leased(&files, runs, "a1").unwrap());
    forget_leases(&files, runs, "a1").unwrap();
    assert!(!files.exists(&runs.join("a1.lease")).unwrap());
    forget_leases(&files, runs, "a1").unwrap();
    assert!(!is_leased(&files, runs, "a1").unwrap());

    // Neither what it said that cannot be read, nor written, goes unseen.
    files.create_dir_all(&runs.join("a1.lease")).unwrap();
    assert!(is_leased(&files, runs, "a1").is_err());
    assert!(forget_leases(&files, runs, "a1").is_err());
    let (file, _) = say_lease(&files, work, "a1", &lease_path()).unwrap_err();
    assert_eq!(file, runs.join("a1.lease"));
}
