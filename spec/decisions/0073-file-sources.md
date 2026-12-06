# 0073 · File sources are read in phase 0.6

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`extract/files.md`, MG-REQ-0451 to MG-REQ-0457; MG-REQ-0376.6)

## Context
`kind = "files"` has been declared since phase 0.3 (MG-REQ-0401, MG-REQ-0376.4, MG-REQ-0376.6),
but no rule said how files are listed, read, typed, tracked or landed in raw. The owner wants
Parquet and CSV read in phase 0.6, and delegated the design to the specifier.

## Decision
- The file is the unit of change. Each load reads only new and changed files, identified by
  relative path, size and modification time, and records them in a new ops table,
  `ops.load_files`. `incremental`, `overlap` and `compare` do not apply to file tables.
- Reading is strict: a malformed row or a value that does not cast fails the table; no row
  is skipped silently (correctness before availability).
- Types: Parquet from the file; CSV and JSON from `columns`, else inferred once from the
  whole first file, then fixed by raw. Schema drift follows MG-REQ-0406 and MG-REQ-0407.
- Raw rows carry `_source_file` and `_source_row`. The current table is defined per file;
  a vanished file is kept by default (drop folders are often emptied after delivery) and
  deleted only with `vanished = "delete"`.
- Mergus never writes, moves or deletes source files.
- JSON is included: DuckDB reads it with the same strictness at no extra cost.
- Phase 0.6 reads local directories only. Object stores wait for their credentials
  (MG-REQ-1006, phase 0.9), so no credential design is invented here.
- `mode = "live"` with `engine = "parquet"` (MG-REQ-0409.1) is unchanged.

## Consequences
- MG-REQ-0376.6 gains the keys of MG-REQ-0451 from phase 0.6 (a minor version of the source
  schema, MG-REQ-0204).
- The ops contract gains `ops.load_files`.
- Hive partition columns, compression by extension and nested JSON come from DuckDB, so
  they add no dependency.
