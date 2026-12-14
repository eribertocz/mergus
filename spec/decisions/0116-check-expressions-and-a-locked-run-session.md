# 0116 · Check expressions read only their row; the run session is locked

- Status: accepted
- Date: 2026-12-14
- Context for: `quality/tests.md` MG-REQ-0807, `architecture/ports.md` MG-REQ-0134, #677,
  audit finding AUD-06 (decision 0112)

## Context
Model SQL is checked by MG-REQ-0374, but a test's `expr` was checked only for clock functions
(`mergus-quality/src/expr.rs:10-24`) and spliced into a query (line 42), while the run session
kept external access on (`mergus-engine-duckdb/src/segment.rs:127-137`). A check such as
`expr('(SELECT count(*) FROM read_text(''/home/u/.ssh/id_rsa'')) > 0')` or
`getenv('MERGUS_SECRET_X') LIKE 'a%'` could read a file or a secret one pass or fail at a time.

## Decision
- Two layers, so that one missed construct is not enough: a static rule on check expressions
  (no subquery, table function or table reference; no environment, sequence, setting or
  variable function), and a runtime lock of the session after setup.
- Both are security fixes and land in phase 0.8, during the freeze if needed (MG-REQ-1793).

## Consequences
- Implementation issues in `mergus-quality` and `mergus-ports` follow, in milestone 0.8.
- Allowlisting scalar functions for model SQL stays with #684 (phase 0.9).
