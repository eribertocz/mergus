# 0115 · A NULL in a declared key stops the load before anything is committed

- Status: accepted
- Date: 2026-12-14
- Context for: `extract/loads.md` MG-REQ-0417, #679, audit finding AUD-08 (decision 0112)

## Context
Keyed reads page with `WHERE key > ? ORDER BY key LIMIT ?` (`mergus-source/src/read.rs:212-236`).
NULL sorts last and `NULL > ?` is never true, so rows with a NULL key are never read when the
table is larger than one chunk, and the load still reports success. No rule said what a NULL
key does.

## Decision
A keyed read counts NULL keys first, in the same snapshot, and stops with a project error
(exit code 1) that names the table, the key columns and the count. Reading NULL-key rows in
a separate pass was rejected: a key that can be NULL cannot identify rows for incremental
loads, deletes or resume, so the declaration is the defect.

## Consequences
An implementation issue in `mergus-source` follows, in milestone 0.8, as a fix.
