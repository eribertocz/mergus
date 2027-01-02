//! MG-REQ-0161: the simulator injects every fault of the rule, each drawn from a seed so that
//! it replays exactly (MG-REQ-0162), in simulated time (MG-REQ-0163).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mergus_contracts::Text;
use mergus_ports::{
    Clock, Database, DatabaseLocation, DuckLakeCatalog, FileSystem, ObjectStore, PortError,
    SourceConnector, Timestamp, sql,
};
use mergus_sim::{
    ClockFaults, CrashingFileSystem, CrashingObjectStore, DatabaseFaults, DuckLakeFaults,
    ObjectStoreFaults, Rate, SimClock, SimCrash, SimDatabase, SimDuckLake, SimFileSystem,
    SimObjectStore, SimScheduler, SimSourceConnector, SimTriggers, SourceFaults, Turn,
};

const START: Timestamp = Timestamp::from_unix_nanos(1_800_000_000_000_000_000);

#[cfg(test)]
fn clock(seed: u64, faults: ClockFaults) -> Arc<SimClock> {
    Arc::new(SimClock::new(seed, START, faults))
}

#[cfg(test)]
fn is_simulated(result: &Result<impl std::fmt::Debug, PortError>, what: &str) -> bool {
    match result {
        Err(PortError::Failed(message)) => message.text::<Text, _>().to_string().starts_with(what),
        Err(PortError::Unreachable(cause)) => {
            matches!(&cause.detail, Some(mergus_ports::Said::Verbatim(said)) if said.starts_with(what))
        }
        _ => false,
    }
}

/// Writes `a`, `b` and `c`, one step each, and returns which writes the crash let through.
#[cfg(test)]
fn three_writes(crash: &Arc<SimCrash>) -> Vec<bool> {
    let inner = Arc::new(SimObjectStore::new(
        1,
        ObjectStoreFaults::default(),
        clock(1, ClockFaults::default()),
    ));
    let store = CrashingObjectStore::new(
        Arc::clone(&inner) as Arc<dyn ObjectStore>,
        Arc::clone(crash),
    );
    for key in ["a", "b", "c"] {
        let written = store.put(key, b"x");
        assert_eq!(written.is_err(), crash.crashed());
    }
    // The process is dead: every later call fails too, reads included.
    assert_eq!(store.list("").is_err(), crash.crashed());
    ["a", "b", "c"]
        .iter()
        .map(|key| inner.get(key).is_ok())
        .collect()
}

#[cfg(test)]
fn crash_at_any_step_between_two_writes() {
    assert_eq!(
        three_writes(&Arc::new(SimCrash::never())),
        [true, true, true]
    );
    // A crash at step 1 falls between the first and the second write.
    let between = Arc::new(SimCrash::at(1));
    assert_eq!(three_writes(&between), [true, false, false]);
    assert!(between.crashed());
    for step in 0..3 {
        let kept = three_writes(&Arc::new(SimCrash::at(step)));
        assert_eq!(
            kept.iter().filter(|kept| **kept).count(),
            usize::try_from(step).unwrap()
        );
    }
    // A crash drawn from a seed falls at the same step on every replay.
    let drawn = |seed| SimCrash::drawn(seed, 3).step();
    assert_eq!(drawn(11), drawn(11));
    assert!((0..64).all(|seed| drawn(seed).is_some_and(|step| step < 3)));

    let files = CrashingFileSystem::new(Arc::new(SimFileSystem::new()), Arc::new(SimCrash::at(1)));
    files.write(Path::new("one"), b"1").unwrap();
    assert!(is_simulated(
        &files.write(Path::new("two"), b"2"),
        "simulated crash"
    ));
    assert!(is_simulated(
        &files.read(Path::new("one")),
        "simulated crash"
    ));
}

#[cfg(test)]
fn object_store_faults() {
    let shared = clock(2, ClockFaults::default());
    let faults = ObjectStoreFaults {
        error: Rate::per_million(250_000),
        latency: Rate::ALWAYS,
        latency_duration: Duration::from_secs(1),
        partial: Rate::per_million(500_000),
        lost_write: Rate::per_million(500_000),
    };
    let run = |seed| {
        let store = SimObjectStore::new(seed, faults, Arc::clone(&shared));
        (0..32)
            .map(|i| {
                let key = format!("k{i}");
                (store.put(&key, b"0123456789"), store.get(&key))
            })
            .collect::<Vec<_>>()
    };
    let first = run(3);
    assert_eq!(first, run(3));
    assert!(
        first
            .iter()
            .any(|(put, _)| is_simulated(put, "simulated object-store error"))
    );
    let lost = |(put, get): &(Result<(), PortError>, Result<Vec<u8>, PortError>)| {
        put.is_ok() && matches!(get, Err(PortError::NotFound(_)))
    };
    assert!(first.iter().any(lost));
    assert!(
        first
            .iter()
            .any(|(_, get)| get.as_ref().is_ok_and(|bytes| bytes.len() < 10))
    );
    // Both runs slept one simulated second on each of their 64 calls, without waiting.
    assert_eq!(shared.monotonic().elapsed(), Duration::from_secs(2 * 64));
}

#[cfg(test)]
fn catalog() -> DuckLakeCatalog {
    DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: "metadata.ducklake".to_owned(),
        data_path: "data/".to_owned(),
        encrypted: false,
        writer: None,
    }
}

#[cfg(test)]
fn ducklake_catalog_errors() {
    let database = SimDatabase::new(4, DatabaseFaults::default());
    database.record_execute("INSERT INTO lake.items VALUES (1)", Vec::new(), 1);
    let failing = SimDuckLake::new(
        4,
        DuckLakeFaults {
            catalog_error: Rate::ALWAYS,
        },
        database.clone(),
    );
    let mut connection = failing.connect(&DatabaseLocation::InMemory).unwrap();
    let attached = connection.attach_ducklake(&catalog(), &mergus_ports::DuckLakeAccess::default());
    assert!(is_simulated(&attached, "simulated DuckLake catalog error"));
    assert!(database.attached().is_empty());

    let run = |seed| {
        let faults = DuckLakeFaults {
            catalog_error: Rate::per_million(300_000),
        };
        let lake = SimDuckLake::new(seed, faults, database.clone());
        let mut connection = lake.connect(&DatabaseLocation::InMemory).unwrap();
        let mut results = Vec::new();
        for _ in 0..16 {
            results.push(
                connection
                    .attach_ducklake(&catalog(), &mergus_ports::DuckLakeAccess::default())
                    .map(|()| 0),
            );
            results.push(connection.execute(&sql!("INSERT INTO lake.items VALUES (1)"), &[]));
        }
        results
    };
    let first = run(5);
    assert_eq!(first, run(5));
    assert!(
        first
            .iter()
            .any(|result| is_simulated(result, "simulated DuckLake catalog error"))
    );
    assert!(first.iter().any(|result| result == &Ok(1)));
}

#[cfg(test)]
fn ducklake_catalog_errors_stop_after_detach() {
    let database = SimDatabase::new(4, DatabaseFaults::default());
    let insert = sql!("INSERT INTO lake.items VALUES (1)");
    database.record_execute(insert.clone(), Vec::new(), 1);
    database.record_execute("DETACH \"lake\"", Vec::new(), 0);
    database.record_execute(
        "DROP TEMPORARY SECRET IF EXISTS \"mergus_source_lake\"",
        Vec::new(),
        0,
    );
    let faults = DuckLakeFaults {
        catalog_error: Rate::per_million(500_000),
    };
    let lake = SimDuckLake::new(10, faults, database);
    let mut connection = lake.connect(&DatabaseLocation::InMemory).unwrap();
    while connection
        .attach_ducklake(&catalog(), &mergus_ports::DuckLakeAccess::default())
        .is_err()
    {}
    let attached: Vec<_> = (0..32).map(|_| connection.execute(&insert, &[])).collect();
    assert!(
        attached
            .iter()
            .any(|result| is_simulated(result, "simulated DuckLake"))
    );
    connection.detach("lake").unwrap();
    assert!((0..32).all(|_| connection.execute(&insert, &[]) == Ok(1)));
}

#[cfg(test)]
fn source_faults() {
    let read = |seed, faults| {
        let connector = SimSourceConnector::new(seed, faults);
        let batches = |tag: &str| (0..3).map(|i| format!("{tag}{i}").into_bytes()).collect();
        connector.register("orders", batches("v1-"), Some(batches("v2-")));
        let mut reader = connector.open("orders")?;
        let mut read = Vec::new();
        while let Some(batch) = reader.next_batch()? {
            assert!(read.len() < 10, "the source does not end");
            read.push(String::from_utf8(batch).unwrap());
        }
        Ok::<_, PortError>(read)
    };
    let change = SourceFaults {
        change: Rate::per_million(400_000),
        ..SourceFaults::default()
    };
    // The source changes between two batches of one read: it yields both versions.
    let mixes = |read: &[String]| {
        read.iter().any(|batch| batch.starts_with("v1-"))
            && read.iter().any(|batch| batch.starts_with("v2-"))
    };
    let seed = (0..64)
        .find(|seed| mixes(&read(*seed, change).unwrap()))
        .unwrap();
    assert_eq!(read(seed, change), read(seed, change));
    assert_eq!(read(seed, change).unwrap().len(), 3);
    let fail = SourceFaults {
        fail: Rate::ALWAYS,
        ..SourceFaults::default()
    };
    assert!(is_simulated(&read(6, fail), "simulated"));
    let partial = SourceFaults {
        partial: Rate::ALWAYS,
        ..SourceFaults::default()
    };
    assert!(read(6, partial).unwrap().len() < 3);
}

#[cfg(test)]
fn clock_faults() {
    let faults = ClockFaults {
        jump: Rate::per_million(500_000),
        jump_size: Duration::from_secs(60),
        skew_per_million: 1_000,
    };
    let readings = |seed| {
        let clock = clock(seed, faults);
        (0..16)
            .map(|_| {
                clock.sleep(Duration::from_secs(1));
                clock.now().unix_nanos()
            })
            .collect::<Vec<_>>()
    };
    let first = readings(7);
    assert_eq!(first, readings(7));
    assert!(
        first.windows(2).any(|pair| pair[1] < pair[0]),
        "a backward jump"
    );
    assert!(
        first
            .windows(2)
            .any(|pair| pair[1] - pair[0] == 1_001_000_000),
        "a skewed second"
    );
}

/// Two writers put versions of one object while a reader reads it, in an order drawn from
/// the seed; returns what the reader saw.
#[cfg(test)]
fn concurrent_run(seed: u64) -> Vec<Turn<String>> {
    let store = SimObjectStore::new(
        seed,
        ObjectStoreFaults::default(),
        clock(seed, ClockFaults::default()),
    );
    store.put("object", b"none").unwrap();
    let writer = |name: &str| (0..4).map(|i| format!("{name}{i}")).collect::<Vec<_>>();
    let reader = vec![String::new(); 4];
    let turns = SimScheduler::new(seed).interleave(vec![writer("a"), writer("b"), reader]);
    let mut seen = Vec::new();
    for turn in turns {
        if turn.actor == 2 {
            let bytes = store.get("object").unwrap();
            seen.push(Turn {
                actor: turn.actor,
                step: String::from_utf8(bytes).unwrap(),
            });
        } else {
            store.put("object", turn.step.as_bytes()).unwrap();
            seen.push(turn);
        }
    }
    seen
}

#[cfg(test)]
fn concurrent_writers_and_readers() {
    let first = concurrent_run(8);
    assert_eq!(first, concurrent_run(8));
    assert_eq!(first.len(), 12);
    // Each actor keeps its own order; the actors interleave.
    let of = |actor| {
        first
            .iter()
            .filter(|turn| turn.actor == actor)
            .map(|turn| turn.step.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(of(0), ["a0", "a1", "a2", "a3"]);
    assert_eq!(of(1), ["b0", "b1", "b2", "b3"]);
    assert!((0..64).any(|seed| concurrent_run(seed) != first));
    let actors: Vec<_> = first.iter().map(|turn| turn.actor).collect();
    assert!(actors.windows(2).any(|pair| pair[0] != pair[1]));
}

#[cfg(test)]
fn simultaneous_triggers() {
    let fire = |seed| {
        let clock = clock(seed, ClockFaults::default());
        let triggers = SimTriggers::new(seed, Arc::clone(&clock));
        triggers.schedule("hourly", Duration::from_secs(3_600));
        triggers.schedule("upstream", Duration::from_secs(3_600));
        triggers.schedule("daily", Duration::from_secs(86_400));
        let first = triggers.fire_next();
        let at = clock.monotonic().elapsed();
        (first, at, triggers.fire_next(), triggers.fire_next())
    };
    let (both, at, daily, none) = fire(9);
    assert_eq!(fire(9), (both.clone(), at, daily.clone(), none.clone()));
    let mut sorted = both.clone();
    sorted.sort();
    assert_eq!(sorted, ["hourly", "upstream"]);
    assert_eq!(at, Duration::from_secs(3_600));
    assert_eq!(daily, ["daily"]);
    assert!(none.is_empty());
    // The seed draws which of the two simultaneous triggers comes first.
    assert!((0..64).any(|seed| fire(seed).0 != both));
}

#[test]
fn mg_req_0161_simulator_injects_every_fault() {
    crash_at_any_step_between_two_writes();
    object_store_faults();
    ducklake_catalog_errors();
    ducklake_catalog_errors_stop_after_detach();
    source_faults();
    clock_faults();
    concurrent_writers_and_readers();
    simultaneous_triggers();
}

#[test]
fn mg_req_0127_fault_classes_are_those_of_mg_req_0161() {
    // The classes of MG-REQ-0161, in its order: a process crash, the four faults of the
    // object store, DuckLake catalog errors, the three faults of a source mid-extraction,
    // clock jumps and skew, concurrent writers and readers, and simultaneous triggers.
    let names: Vec<&str> = mergus_sim::FaultClass::ALL
        .iter()
        .map(|class| class.name())
        .collect();
    assert_eq!(
        names,
        [
            "crash",
            "object-store-error",
            "object-store-latency",
            "object-store-partial-response",
            "object-store-lost-write",
            "ducklake-catalog-error",
            "source-change",
            "source-failure",
            "source-partial-data",
            "clock-jump",
            "clock-skew",
            "concurrent-writers-and-readers",
            "simultaneous-triggers",
        ]
    );
}
