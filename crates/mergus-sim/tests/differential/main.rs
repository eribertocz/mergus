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
mod real;
#[cfg(test)]
mod rows;

/// The seeds of the pull-request sample, which must fit the CI budget of MG-REQ-0166.
const SEEDS: u64 = 4;

#[test]
fn mg_req_0164_differential_pairs_agree() {
    let Some(real) = real::Real::find() else {
        return;
    };
    for seed in 0..SEEDS {
        engines::agree(&real, seed);
        fused::agree(&real, seed);
        incremental::agree(&real, seed);
        pinned::agree(&real, seed);
    }
}
