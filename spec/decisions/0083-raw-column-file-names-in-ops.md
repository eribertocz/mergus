# 0083 · The file name of a raw column is kept in ops.raw_columns

- Status: accepted
- Date: 2026-12-06
- Rules: MG-REQ-0455.4
- Issue: #531

## Context

MG-REQ-0455.4 kept the file name of each raw column in its column comment. The storage port
(`StorageAdapter`) cannot write or read column comments, and a load needs that name back to
hold a raw name: after `Nombre`, `nombre` were stored as `Nombre`, `nombre_1`, the next load
must know that `nombre_1` holds `nombre`.

## Decision

The name is kept in a new ops table, `ops.raw_columns` (`load_id`, `source`, `table`,
`raw_name`, `file_name`), written with the load's `ops.loads` row like `ops.load_files`. The
runtime already writes ops tables, so the storage port does not change. A raw column with no
row holds its own name.

## Consequences

What the user sees does not change: names in raw are the same, and the report line is the
same. The column comment is not written.
