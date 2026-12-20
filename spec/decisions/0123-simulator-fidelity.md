# 0123 · A simulator that models durability, from 0.9

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-0118, MG-REQ-0119, MG-REQ-0127 to MG-REQ-0129, MG-REQ-0135,
  `architecture/testing.md`, roadmap phase 0.9

## Context
The audit of 2026-12-14 (decision 0112, issue #681) found that the simulated file system
stores every write at once and a crash only refuses later calls: there is no sync, no power
loss, no torn write and no full disk, so the simulator cannot find a durability defect.
Crash points are chosen by `pick % 40` and `pick % 24`, so most points are never reached.
Source, object-store, network and clock faults exist but no runtime scenario uses them; gold
is a model, not the DuckLake adapter; crash and concurrency are never combined; every pull
request runs seeds 0 to 999; the campaign runs a debug build and calls wall time simulated
time; INV-02 has no test and INV-09 is not in the campaign. The Invariants gate is therefore
weaker than its name.

## Decision
- Storage is volatile until synced, and a crash may tear the last write (MG-REQ-0118).
- Crash points are enumerated per scenario and each is reached (MG-REQ-0119).
- Every fault class is used, with crash and concurrency combined (MG-REQ-0127).
- Gold runs through the real adapter (MG-REQ-0128).
- Seeds follow the head commit, the campaign runs a release build and measures what it
  reached (MG-REQ-0129); every due invariant is in it (MG-REQ-0135).

## Consequences
The first runs of the stronger simulator may find durability defects in code released up to
0.8; each is a bug fix with a failing seed as its test, in a patch when it affects a release.

## Amendment 2026-12-20: gold on the real database (#834)
DuckDB and DuckLake do their own file I/O and cannot be routed through the `FileSystem` port
without `unsafe` (MG-REQ-0009). Gold is therefore simulated through the real adapter on the
real database in a scratch directory, with faults injected at the `Database` port
(MG-REQ-0128). A DuckLake interpreted over the simulated file system was rejected: it is a
model of gold. The scenarios move to tests of `mergus-sim`. Crash points, fault classes and
invariants are reported as `simulation-*` lines on standard output and checked by
`cargo xtask simulation` (MG-REQ-0119, MG-REQ-0127, MG-REQ-0129.3, MG-REQ-0135).
