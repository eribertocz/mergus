---
id: extract-files
title: File sources (Parquet, CSV, JSON)
crate: mergus-source
phase: "0.6"
status: draft
depends_on: [extract-sources, extract-loads, storage-raw]
---

# File sources

A source of `kind = "files"` in `mode = "copy"` reads files under its `location` and lands
them in raw like a database table. The unit of change is the file: each run reads only the
files that are new or changed since the last committed load.

```toml
# sources/exports.toml
kind = "files"
location = "data/exports"            # relative to the project root

[tables.orders]
path = "orders/*.csv.gz"             # glob under location
format = "csv"
key = "order_id"                     # optional
vanished = "keep"                    # keep | delete
delimiter = ";"
columns = { order_id = "BIGINT", placed_at = "TIMESTAMP" }

[tables.events]
path = "events/**/*.parquet"
format = "parquet"
hive_partitioning = true
```

| Situation | Effect on raw |
|---|---|
| New file | Its rows are a new version, appended |
| Changed file (same path, other size or modification time) | Read again; its rows replace the rows it gave before |
| Vanished file | `keep`: nothing; `delete`: the rows it gave are marked deleted |
| Unchanged file | Not read |

### MG-REQ-0451 · Keys of a file table

With `kind = "files"`, a table MUST accept, besides `path`, `format` and `key` of
MG-REQ-0376.6, exactly these keys, and every other key MUST be a validation error:

1. MG-REQ-0451.1: `vanished`: `keep` (default) or `delete` (MG-REQ-0455);
2. MG-REQ-0451.2: `columns`: a table of column name to DuckDB type name, which fixes those
   columns' types (MG-REQ-0454);
3. MG-REQ-0451.3: `hive_partitioning`: a boolean, default false; when true, each `name=value`
   directory of a file's path under `location` is a `VARCHAR` column `name`;
4. MG-REQ-0451.4: with `format = "csv"` only: `delimiter` (one character, default `,`),
   `quote` (one character, default `"`), `escape` (one character, default the quote),
   `header` (boolean, default true), `null` (a string, default the empty string) and
   `encoding` (`utf-8`, the default, `utf-16` or `latin-1`);
5. MG-REQ-0451.5: `incremental`, `overlap`, `delete_check` and `delete_window`, and `deletes`
   other than `none` or `column:<name>`, are validation errors on a file table: the file is
   the unit of change;
6. MG-REQ-0451.6: a source of `kind = "files"` accepts only `mode = "copy"` in this phase;
   `location` that is an object-store URL (`s3://`, `gs://`, `az://`, `https://`) is a
   validation error until object-storage credentials are due (MG-REQ-1006).

- Kind: behavior
- Verify: test `mg_req_0451_file_table_keys`
- Depends: MG-REQ-0376

### MG-REQ-0452 · Which files belong to a table

The files of a table MUST be the regular files under `location` whose path relative to
`location` matches `path`, listed once at the start of the table's extraction:

1. MG-REQ-0452.1: `path` uses `/` on every system; `*` and `?` match within one directory
   level, `**` matches zero or more levels, `[...]` matches one character of a set; matching
   is case-sensitive;
2. MG-REQ-0452.2: a file or directory whose name starts with `.` or `_` is ignored, and so is
   everything under such a directory; symbolic links are not followed;
3. MG-REQ-0452.3: the files are ordered by relative path, compared byte by byte in UTF-8;
   that order is the order of reading and of every list Mergus prints;
4. MG-REQ-0452.4: each file is identified by its relative path, its size in bytes and its
   modification time truncated to the second, in UTC, as listed;
5. MG-REQ-0452.5: a `location` that does not exist or is not a directory fails the table with
   a typed error (`MG-04xx`) naming the source and the location; no matching file is not an
   error: the table loads nothing and the report says `no files match <path>`.

- Kind: behavior
- Verify: test `mg_req_0452_file_listing`

### MG-REQ-0453 · Only new and changed files are read

A load of a file table MUST read only the files whose identity (MG-REQ-0452.4) differs from
the one recorded for their path by the last load whose result is `ok`:

1. MG-REQ-0453.1: every file a load reads is recorded in `ops.load_files` (MG-REQ-0457) with
   the load's `load_id`, after the raw commit and with its `ops.loads` row;
2. MG-REQ-0453.2: a file is read whole, in one chunk, and each file is one commit to
   `__changes` (MG-REQ-0418.1); an interrupted load resumes with the same `load_id` and
   skips the files already committed in it (MG-REQ-0418.2);
3. MG-REQ-0453.3: if a file's size or modification time differs after it is read from what was
   listed, the file changed while being read: the table fails with a typed error
   (`MG-04xx`) naming the file, and the next run reads it again;
4. MG-REQ-0453.4: `ops.loads.mode` is `full` for the first load of a table and `incremental`
   after; both watermarks are NULL.

- Kind: behavior
- Verify: test `mg_req_0453_only_new_and_changed_files_read`
- Depends: MG-REQ-0418, MG-REQ-0514

### MG-REQ-0454 · Reading and types

Files MUST be read by DuckDB (`read_parquet`, `read_csv`, `read_json`) through the `Database`
port, strictly, and land with native types (MG-REQ-0511):

1. MG-REQ-0454.1: a CSV or JSON file with a malformed row or a value that does not cast to its
   column's type fails the table with a typed error (`MG-04xx`) naming the file and the line;
   no row is skipped;
2. MG-REQ-0454.2: CSV and JSON files ending in `.gz` or `.zst` are decompressed; JSON is either
   one object per line or one top-level array of objects; nested objects and arrays keep
   DuckDB's `STRUCT` and `LIST` types;
3. MG-REQ-0454.3: Parquet types come from the file; a column named in `columns` is cast to the
   declared type;
4. MG-REQ-0454.4: on the first load, a CSV or JSON column not named in `columns` takes the type
   DuckDB infers from the whole of the first file (sample size of the whole file); after
   that, every column keeps the type it has in raw, and a file whose value does not cast to it
   fails under MG-REQ-0454.1;
5. MG-REQ-0454.5: a file may lack a column that raw has: its rows hold NULL there and the
   report notes the file and the column; a column that raw does not have is an added column
   (MG-REQ-0407.3) and passes through MG-REQ-0406; two files whose types for one column differ
   follow MG-REQ-0407;
6. MG-REQ-0454.6: the files are read through the `Database` port of the extraction connection,
   with DuckDB's external access limited to `location`; only the columns used by the project
   are read from Parquet (MG-REQ-0404).

- Kind: behavior
- Verify: test `mg_req_0454_files_read_strictly_with_native_types`
- Depends: MG-REQ-0196, MG-REQ-0407, MG-REQ-0511

### MG-REQ-0455 · Rows of a file in raw

Every raw table of a file source MUST have, besides the columns of MG-REQ-0512, `_source_file`
(`VARCHAR`, the relative path) and `_source_row` (`BIGINT`, the row's position in its file,
from 1), and its current table MUST be defined by file:

1. MG-REQ-0455.1: without `key`, the current table holds the rows of the latest read of each
   file that has not vanished under `vanished = "delete"`; this replaces, for file tables,
   the "rows of the latest load" of MG-REQ-0518;
2. MG-REQ-0455.2: with `key`, the current row of a key is the one of the file read last, in
   the order of loads and then of MG-REQ-0452.3; a key twice in one file is the error of
   MG-REQ-0518.3; a key in two files of one load is a new version, not an error;
3. MG-REQ-0455.3: a changed file's earlier rows leave the current table; with `key`, a key
   whose current row came from that file and that its new version lacks is marked deleted;
4. MG-REQ-0455.4: with `vanished = "delete"`, the rows whose current version came from a file
   that no longer matches `path` are marked deleted (MG-REQ-0518.2); with `keep`, they stay.

- Kind: behavior
- Verify: test `mg_req_0455_file_rows_in_raw`
- Depends: MG-REQ-0512, MG-REQ-0518

### MG-REQ-0456 · Files are never changed

Mergus MUST open source files read-only and MUST NOT move, rename, delete or write any file or
directory under `location`.

- Kind: behavior
- Verify: test `mg_req_0456_source_files_untouched`

### MG-REQ-0457 · The file registry

Each file read by a load MUST be one row of `ops.load_files`:

| Column | Type | Value |
|---|---|---|
| `load_id` | `VARCHAR` | the load of MG-REQ-0514 |
| `source`, `table` | `VARCHAR` | as in `ops.loads` |
| `path` | `VARCHAR` | relative to `location` |
| `size_bytes` | `BIGINT` | as listed |
| `modified_at` | `TIMESTAMPTZ` | as listed, UTC, whole seconds |
| `rows` | `BIGINT` | rows read from the file |
| `vanished_at` | `TIMESTAMPTZ` | NULL; set on a new row when a load finds the file gone |

1. MG-REQ-0457.1: rows of a load are ignored by every reader unless its `ops.loads` row has
   `result = 'ok'`, as for `__changes` (MG-REQ-0518.1);
2. MG-REQ-0457.2: a vanished file gets one row with `rows` 0 and `vanished_at` the load's
   `_extracted_at`, whatever `vanished` says, so that it is not reported again.

- Kind: behavior
- Verify: test `mg_req_0457_file_registry`
- Depends: MG-REQ-0514
