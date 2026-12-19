# 0137 · Load rows, breach without age, `examples`, cancel on Windows

- Status: accepted
- Date: 2026-12-19
- Context for: MG-REQ-0731, MG-REQ-0732, MG-REQ-0361, MG-REQ-0748, #779, #589.

## Context
The implementer of #589 found four gaps:
- `ops.loads` in the ops database had no vocabulary for `status`, and no rule said when a run
  journals its `load` lines. MG-REQ-0731.1 reads that table, so freshness had nothing to read.
  The load registry of MG-REQ-0514 (in the DuckLake ops zone) holds the same facts under other
  column names.
- MG-REQ-0732.1 did not say whether a table with no age is in breach.
- MG-REQ-0733.7 asks for `examples` on every key, which MG-REQ-0361 did not allow.
- MG-REQ-0748.6 sends Ctrl-Break to the child on Windows. That needs a system call through
  `unsafe`, which MG-REQ-0170 allows only in the DuckDB, Polars and Python bindings.

## Decision
- The ops `ops.loads` row is derived from the registry row: one row per registry row, journaled
  once that row commits, with `status` `succeeded` or `failed` from `result`.
- A gold table with no age is never in breach, as MG-REQ-0731.3 already said for a table that
  reads no raw table.
- `examples` joins the keywords allowed in configuration schemas.
- On Unix, the second Ctrl-C and SIGTERM both send SIGINT to the child's process group, so the
  child cancels cleanly. On Windows:
  - the close event reaches the child too, and the child cancels itself;
  - on a second Ctrl-C, the scheduler ends the child, and the next run recovers the child's
    journal as `crashed`.

  The Windows path was chosen over a new `unsafe` binding: it keeps MG-REQ-0170, and the
  outcome is still recorded honestly.

## Consequences
- `mergus_ops` gains no column, so its version does not change.
- A run interrupted twice on Windows shows `crashed`, not `cancelled`. Its lease expires as
  MG-REQ-0734 says.
