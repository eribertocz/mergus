# 0073 · File sources are read in phase 0.6

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`extract/files.md`, MG-REQ-0451 to MG-REQ-0459; MG-REQ-0376.6)

## Context
`kind = "files"` has been declared since phase 0.3 (MG-REQ-0401, MG-REQ-0376.4, MG-REQ-0376.6),
but no rule said how files are listed, read, typed, tracked or landed in raw. The owner wants
Parquet and CSV read in phase 0.6, and delegated the design to the specifier.

## Decision
- One table gathers any number of files, from one or several globs over any folders.
- The file is the unit of change, and its content decides: size and modification time are
  a fast filter, SHA-256 settles it. A touched file is not re-read; a copy or a move of a
  loaded file is a duplicate and is not loaded twice. `incremental`, `overlap` and `compare`
  do not apply to file tables.
- Columns are matched by a normalized name, never by position, with `rename` for clashes;
  the original header is kept as the column comment.
- CSV dialects are detected per file over the whole file unless declared, so files of one
  table may differ in delimiter, quote or header; the dialect used is recorded.
- Types are inferred once, on the first load, as the narrowest lossless common type of every
  file, then held: later files must cast without loss, else MG-REQ-0407 stops the table.
- Reading is strict: a malformed record fails the table; no row is skipped silently.
- Raw rows carry `_source_file` and `_source_row`; the current table is defined per file; a
  vanished file is kept by default (drop folders are often emptied after delivery).
- Every file considered is recorded in `ops.load_files`, with hash, status and dialect.
- Mergus never writes, moves or deletes source files.
- JSON is included; DuckDB reads it as strictly as CSV and Parquet.
- Phase 0.6 reads local directories only. Object stores wait for their credentials
  (MG-REQ-1006, phase 0.9), so no credential design is invented here.
- `mode = "live"` with `engine = "parquet"` (MG-REQ-0409.1) is unchanged.

## Consequences
- MG-REQ-0376.6 gains the keys of MG-REQ-0451 from phase 0.6 (a minor version of the source
  schema, MG-REQ-0204).
- The ops contract gains `ops.load_files`.
- Hive partition columns, compression by extension and nested JSON come from DuckDB, so
  they add no dependency.
