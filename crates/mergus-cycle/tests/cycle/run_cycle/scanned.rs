//! MG-REQ-0718.2 on a real DuckLake raw: the bytes the plan scans are the sizes of the files
//! of the raw tables its computed steps read, at the snapshot the segments read, measured
//! after the extractions, and the run stops before the first segment when they cross the
//! limit. Returns at once when an extension is not cached and cannot be downloaded, except
//! in CI (`CI` set), where that fails the test.

use mergus_adapter::FileSizes;
use mergus_cycle::{Limit, LimitStop, Limits, Run, RunError, RunReport};
use mergus_load::{SqlCatalog, measure_raw, open_store, take_raw_snapshot};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{CancelToken, Environment, FileSystem, Timestamp};
use mergus_publish::CANDIDATES;
use mergus_sim::{ClockFaults, SimClock};

use crate::run_cycle::fixture::{cleared, plan, read, work as folder};
use crate::run_cycle::on_disk::{clock, extension_unavailable, scratch};
use crate::run_cycle::raw_inputs::{load_orders, named_work, raw_project, raw_store, write_seed};

/// Orders enough that DuckLake writes a Parquet file rather than inlining them.
const MANY: i64 = 50_000;

/// The real `Database` and a store it can open, or `None` without the extensions.
#[cfg(test)]
fn real_raw() -> Option<(RealDatabase, SqlCatalog)> {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return None;
    };
    let database = RealDatabase::new(&cache_dir);
    let store = raw_store(&scratch());
    match open_store(&database, &RealFileSystem, &store, clock()) {
        Ok(adapter) => drop(adapter),
        Err(error) if extension_unavailable(&error) => {
            assert!(!in_ci, "an extension is unavailable in CI: {error}");
            return None;
        }
        Err(error) => panic!("{error}"),
    }
    Some((database, store))
}

/// The bytes of the files of `app__orders` and `seed__countries` at raw's latest version.
#[cfg(test)]
fn read_by_the_model(database: &RealDatabase, store: &SqlCatalog) -> u64 {
    let raw = open_store(database, &RealFileSystem, store, clock()).unwrap();
    let version = raw.latest().unwrap().unwrap();
    ["raw.app__orders", "raw.seed__countries"]
        .iter()
        .map(|table| raw.file_bytes(table, &version).unwrap())
        .sum()
}

/// The extraction of the run: `MANY` orders and the seed, written into raw.
#[cfg(test)]
fn extract_many(database: &RealDatabase, store: &SqlCatalog) {
    let mut raw = open_store(database, &RealFileSystem, store, clock()).unwrap();
    let many: Vec<(i64, &str)> = (0..MANY).map(|id| (id, "PE")).collect();
    load_orders(&mut raw, &many);
    write_seed(&mut raw);
}

/// The limit stop `report` ended with, `MG-0705`.
#[cfg(test)]
fn stop(report: &RunReport) -> LimitStop {
    assert_eq!(report.error_code(), Some("MG-0705"), "{:?}", report.outcome);
    let Err(RunError::Limit(stopped)) = &report.outcome else {
        panic!("not a limit stop: {:?}", report.outcome);
    };
    stopped.clone()
}

#[test]
fn mg_req_0718_run_stops_at_limit_without_publishing() {
    let Some((database, store)) = real_raw() else {
        return;
    };
    let files = raw_project();
    let project = read(&files);
    let limits = Limits {
        bytes_scanned: Some(1),
        ..Limits::default()
    };
    let clock_now = SimClock::new(7, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let cancel = CancelToken::new();
    let run = Run::begin_with_limits(&files, folder(), "run1", cancel, limits, &clock_now).unwrap();
    let planned = plan(&project, run.available(), 1);
    let adopted = run.adopt(&planned).unwrap();
    let mut work = named_work(&files, &database, &store, Vec::new());
    // Raw is empty until the extraction: only a measure after it finds any file.
    work.extractions.push(Box::new(|_cancel: &CancelToken| {
        extract_many(&database, &store);
        Ok(())
    }));
    work.raw_snapshot = Some(take_raw_snapshot(&database, store.clone()));
    let tables = vec![
        "raw.app__orders".to_owned(),
        "raw.seed__countries".to_owned(),
    ];
    work.bytes_scanned = Some(measure_raw(&database, store.clone(), tables));
    let executed = run.execute(&adopted, &cleared(), &mut work);
    drop(work);
    let report = run.finish(executed);

    let expected = read_by_the_model(&database, &store);
    assert!(expected > 0, "DuckLake wrote no file");
    assert_eq!(
        stop(&report),
        LimitStop {
            limit: Limit::BytesScanned,
            value: 1,
            reached: expected,
        }
    );
    // No segment ran and nothing was published.
    let candidates = files
        .list_dir(&folder().join(CANDIDATES))
        .unwrap_or_default();
    assert!(candidates.is_empty(), "{candidates:?}");
}
