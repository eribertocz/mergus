# 0135 · The locked run session names its own files in `allowed_paths`

- Status: accepted
- Date: 2026-12-17
- Context for: MG-REQ-0134, #756, #708. Completes decision 0116.

## Context
MG-REQ-0134 turns off external access in the run session after setup. The session itself
still reads Parquet boundaries lazily (`read_parquet` over a variable) and writes a step's
output with `COPY ... TO`, both after the lock, so the lock as written broke the run's own
file I/O. The session is opened in `mergus-engine-duckdb`, and test queries run through
`mergus-quality`; #708 listed neither crate.

## Decision
- The session names, one by one in `allowed_paths`, the files it reads or writes for its steps,
  and nothing else. No directory is allowed. A project text can reach only those files, which
  hold data of the same run that the session already reads or writes.
- Rejected: materializing Parquet inputs into tables before the lock and writing output through
  Arrow. That costs memory and spill, against the lazy reads of MG-REQ-0633, for no gain in
  what a project text can reach.
- Rejected: `allowed_directories` set to the run's scratch directory. That would also expose
  the candidates and the other segments' files of the run.

## Consequences
- #708 adds `crates/mergus-engine-duckdb/` and `crates/mergus-quality/` to its files. The
  setup and the lock are made where the session is opened.
- DuckDB refuses to change `allowed_paths` once external access is off (checked in
  `custom_settings.cpp` of the bundled 1.2 source), so every locked session is opened with its
  own list, never one shared by sessions that need different files.
