//! MG-REQ-0164: the differential pairs of section 3 of `architecture/testing.md`, on real
//! engines, with inputs drawn from each seed by the simulator's generator. Each pair must give
//! identical results, or equal multisets of rows when the query has no `ORDER BY`.
//!
//! | Path under test | Reference | Module |
//! |---|---|---|
//! | Incremental load by periods | Full rebuild | [`incremental`] |
//! | Step in DuckDB | Same step in Polars | [`engines`] |
//! | Fused segments and column pruning | Steps executed one by one | [`fused`] |
//! | Pinned read | Direct read of the version | [`pinned`] |
//!
//! This is the pull-request sample: [`SEEDS`] seeds. DuckDB and DuckLake are real; DuckLake's
//! extension is installed into the user cache the first time. Polars runs in a real Python
//! child. Outside CI (`CI` unset), a pair whose engine is missing is skipped; in CI it fails.

#[cfg(test)]
mod draw;
#[cfg(test)]
mod encrypted;
#[cfg(test)]
mod engines;
#[cfg(test)]
mod fused;
#[cfg(test)]
mod incremental;
#[cfg(test)]
mod pinned;
#[cfg(test)]
pub mod real;
#[cfg(test)]
mod rows;

/// The seeds of the pull-request sample, which must fit the CI budget of MG-REQ-0166.
const SEEDS: u64 = 4;

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

/// A pair: it runs both sides on one seed and fails unless they agree.
#[cfg(test)]
type Pair = fn(&real::Real, u64);

/// The pairs, by name.
#[cfg(test)]
const PAIRS: [(&str, Pair); 4] = [
    ("step in DuckDB / in Polars", engines::agree),
    ("fused and pruned / one by one", fused::agree),
    ("incremental by periods / full rebuild", incremental::agree),
    ("pinned read / direct read", pinned::agree),
];

#[test]
fn mg_req_0164_differential_pairs_agree() {
    let Some(real) = real::Real::find() else {
        return;
    };
    for seed in 0..SEEDS {
        for (name, pair) in PAIRS {
            run(name, seed, || pair(&real, seed));
        }
    }
}

/// Runs the pair `name` on `seed`. Any failure inside it, an assertion or an `unwrap`, fails
/// the test with a message that names the pair and the seed, so the seed replays it
/// (MG-REQ-0160).
#[cfg(test)]
fn run(name: &str, seed: u64, pair: impl FnOnce()) {
    eprintln!("pair `{name}`, seed {seed}");
    let Err(payload) = catch_unwind(AssertUnwindSafe(pair)) else {
        return;
    };
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied());
    match message {
        Some(message) => panic!("the pair `{name}` failed on seed {seed}: {message}"),
        None => resume_unwind(payload),
    }
}
