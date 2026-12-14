# 0114 · A live run owns its work: a lock per run; candidates moved in only when complete

- Status: accepted
- Date: 2026-12-14
- Context for: `storage/zones.md` MG-REQ-0503, `run/stages.md` MG-REQ-0705, MG-REQ-0707,
  MG-REQ-0709, #678, audit finding AUD-07 (decision 0112)

## Context
MG-REQ-0503.1 deleted every other run directory at the start of a run, and MG-REQ-0707
deleted incomplete and unused candidates, while MG-REQ-0147 lets two runs of one project race
to publish. A second run therefore deleted the first run's scratch (DuckDB spill, Python
temporary files, step outputs) and its candidates while in use
(`mergus-runtime/src/run/work_zone.rs:36-45`, `run/candidate.rs:103-110`).

## Decision
- A run holds an exclusive lock on `.mergus/work/runs/<run_id>.lock` for its whole life,
  through the `FileSystem` port, like the pointer. Only directories of runs whose lock is free
  are deleted.
- Candidates are written under the run's scratch and renamed into `candidates/` when complete,
  so the shared directory holds complete candidates only.
- Unused complete candidates are deleted only when no other run is alive.

## Consequences
- An implementation issue in `mergus-runtime` follows, in milestone 0.8, as a fix.
- Network file systems where locks may not exclude are covered by audit finding AUD-29.
