---
id: extract-files
title: File sources (CSV, Parquet, JSON)
crate: mergus-source
phase: "0.6"
status: draft
depends_on: [extract-sources, extract-loads, storage-raw]
---

# File sources

A source of `kind = "files"` in `mode = "copy"` reads files under its `location` and lands
them in raw like a database table. One table gathers any number of files, from one file to
thousands spread over many folders. The file is the unit of change: each run reads only the
files that are new or whose content changed, and never the same content twice.

```toml
# sources/exports.toml
kind = "files"
location = "data/exports"                 # relative to the project root

[tables.orders]
path = ["orders/*.csv", "archive/**/orders_*.csv.gz"]   # one glob or a list
format = "csv"                            # delimiter, quote, header detected per file
key = "order_id"
columns = { placed_at = "TIMESTAMP" }     # types fixed by hand, the others inferred
rename = { "Fecha de alta" = "signup_date" }

[tables.legacy]
path = "legacy/*.txt"
format = "csv"
header = false
names = ["id", "amount", "day"]
delimiter = "|"

[tables.events]
path = "events/**/*.parquet"
format = "parquet"
hive_partitioning = true                  # events/year=2026/... gives a column year
vanished = "delete"

[tables.tickets]
path = "tickets/*.jsonl"
format = "json"
```

| Situation | What Mergus does |
|---|---|
| One file, or many files in one or many folders | All files matching `path` form one table |
| Same columns in every file | Matched by name, never by position |
| A file lacks a column | NULL in its rows, noted in the report |
| A file brings a new column | Added to raw after the PII detector (MG-REQ-0406) |
| Same column, other type | Read into the raw type when lossless, else the table stops (MG-REQ-0407) |
| Different delimiters, quotes or headers | Each file's dialect is detected, unless declared |
| `Customer Name` in raw | Kept exactly as `Customer Name`; Mergus renames nothing, `rename` and models do |
| `Customer Name` and `customer_name` | Two columns; joined only by `rename`. DuckDB cannot tell `Nombre` from `nombre`, so the later one is stored as `nombre_1` and the report says so |
| File changed (new content) | Read again; its rows replace the rows it gave |
| File only touched, or copied under another name | Not read again: same content |
| File vanished | `keep` (default): rows stay; `delete`: its rows are marked deleted |

### MG-REQ-0451 · Keys of a file table

With `kind = "files"`, a table MUST accept, besides `format` and `key` of MG-REQ-0376.6,
exactly these keys, and every other key MUST be a validation error:

1. MG-REQ-0451.1: `path` (required): one glob or a non-empty list of globs under `location`;
2. MG-REQ-0451.2: `vanished`: `keep` (default) or `delete` (MG-REQ-0457.4); `columns`: a table
   of column name to DuckDB type name (MG-REQ-0456); `rename`: a table of name in the file to
   raw name (MG-REQ-0455); `hive_partitioning`: a boolean, default false (MG-REQ-0452.6);
3. MG-REQ-0451.3: with `format = "csv"` only: `delimiter`, `quote` and `escape` (one character
   each), `header` (boolean), `null` (a string) and `encoding` (`utf-8`, `utf-16` or
   `latin-1`), each fixed for every file when set and detected per file when not
   (MG-REQ-0454); `names`: a list of raw names, required when `header = false` and refused
   otherwise;
4. MG-REQ-0451.4: `incremental`, `overlap`, `delete_check` and `delete_window`, and `deletes`
   other than `none` or `column:<name>`, are validation errors on a file table: the file is
   the unit of change;
5. MG-REQ-0451.5: the rules of this file apply to `mode = "copy"`; a file source in `live` or
   `connect` mode keeps MG-REQ-0405 and MG-REQ-0409 unchanged, until phase 0.10. In `copy` mode, a `location`
   that is an object-store URL (`s3://`, `gs://`, `az://`, `https://`) is a validation error
   until object-storage credentials are due (MG-REQ-1006).

- Kind: behavior
- Verify: test `mg_req_0451_file_table_keys`
- Depends: MG-REQ-0376

### MG-REQ-0452 · Which files belong to a table

The files of a table MUST be the regular files under `location` whose path relative to
`location` matches one of its globs, listed once at the start of the table's extraction:

1. MG-REQ-0452.1: globs use `/` on every system; `*` and `?` match within one directory level,
   `**` matches zero or more levels, `[...]` one character of a set; matching is
   case-sensitive; a glob without wildcards names one file;
2. MG-REQ-0452.2: a file or directory whose name starts with `.` or `_` is ignored, with
   everything under it; symbolic links are not followed; a file matched by two globs counts
   once;
3. MG-REQ-0452.3: files are ordered by relative path, compared byte by byte in UTF-8; that
   order is the order of reading and of every list Mergus prints;
4. MG-REQ-0452.4: a file is listed with its relative path, its size in bytes and its
   modification time truncated to the second, in UTC;
5. MG-REQ-0452.5: a `location` that does not exist or is not a directory fails the table with a
   typed error with its own next free `MG-04xx` code and exit code 1; no matching file is not an error: the table loads nothing and the
   report says `no files match <globs>`;
6. MG-REQ-0452.6: with `hive_partitioning`, each `name=value` directory of the relative path is
   a `VARCHAR` column `name`, named by MG-REQ-0455; two files whose partition names
   differ follow MG-REQ-0456.4.

- Kind: behavior
- Verify: test `mg_req_0452_file_listing`

### MG-REQ-0453 · Content decides what is read

A load MUST read a file only when its content is not already loaded in the table:

1. MG-REQ-0453.1: a listed file whose path, size and modification time equal the latest ones
   recorded for its path by an `ok` load is unchanged and not opened;
2. MG-REQ-0453.2: any other file is hashed (SHA-256 of its bytes); a hash equal to the one
   recorded for its path means the file was only touched: it is not read, and its new
   modification time is recorded;
3. MG-REQ-0453.3: a new or changed file whose hash equals that of another file whose rows are
   current in the table is a duplicate: it is not read, it is recorded with `duplicate_of`,
   and the report names both paths; vanished files are applied first, so a file moved under
   `vanished = "keep"` is a duplicate of its old path and nothing is reloaded;
4. MG-REQ-0453.4: each file read is one commit to `__changes` (MG-REQ-0418.1); an interrupted
   load resumes with the same `load_id` and skips the files already committed in it
   (MG-REQ-0418.2);
5. MG-REQ-0453.5: a file whose size, modification time or hash after reading differs from what
   was listed changed while being read: the table fails with its own next free `MG-04xx` code and exit code 3
   (retryable), naming
   it, and the next run reads it again;
6. MG-REQ-0453.6: `ops.loads.mode` is `full` for the first load of a table and `incremental`
   after; both watermarks are NULL.

From phase 0.10 the files read are parts of one commit (MG-REQ-0469), and an interrupted load goes on after the last file read.

- Kind: behavior
- Verify: test `mg_req_0453_content_decides_what_is_read`
- Depends: MG-REQ-0418, MG-REQ-0514
- Decision: 0201

### MG-REQ-0454 · Reading each format

Files MUST be read by DuckDB through the `Database` port of the extraction connection, with
external access limited to `location`, strictly: a malformed record, a record with too many
or too few fields, or a value that does not cast to its column's type fails the table with a
typed error with its own next free `MG-04xx` code and exit code 1, naming the file and the line
or record; no row is ever skipped.

1. MG-REQ-0454.1: CSV: a dialect key that is set applies to every file; each one that is not is
   detected per file by DuckDB's sniffer over the whole file, so the result depends only on
   the file's bytes; the dialect used is recorded per file (MG-REQ-0458); files of one table
   may differ in delimiter, quote, escape and header; a UTF-8 byte order mark is dropped;
   encoding defaults to `utf-8`;
2. MG-REQ-0454.2: JSON: either one object per line or one top-level array of objects; each
   top-level key is a column, nested objects and arrays keep DuckDB's `STRUCT` and `LIST`
   types; a record that is not an object fails as malformed; a key absent from a record is
   NULL there;
3. MG-REQ-0454.3: Parquet: names and types come from each file's footer; only the columns the
   project uses are read (MG-REQ-0404); an encrypted Parquet file fails with its own next free `MG-04xx` code and exit code 1;
4. MG-REQ-0454.4: CSV and JSON files ending in `.gz` or `.zst` are decompressed;
5. MG-REQ-0454.5: an empty file, or a CSV file with a header and no rows, gives zero rows and no
   column.

- Kind: behavior
- Verify: test `mg_req_0454_formats_read_strictly`
- Depends: MG-REQ-0196, MG-REQ-0404

### MG-REQ-0455 · Raw keeps the names of the file

A raw column MUST carry its name exactly as the file gives it, unless `rename` gives another or
the name is taken; Mergus never joins two different names by itself. Columns of different
files are matched by their exact name in the file, never by position or by a similar name,
except `names` of a CSV without header, which are given in field order:

1. MG-REQ-0455.1: the raw name of a column is its name in the file, every character kept
   (`nombre.c`, `Nombre Cliente` and `nombreCliente` stay as they are), or the one `rename`
   gives it; models choose the names of gold;
2. MG-REQ-0455.2: `rename` is the only way to join two different names into one raw column:
   every name it maps to one raw name lands in that column, in every file of the table; a
   `rename` target that equals an existing raw column but for letter case is a validation
   error with its own next free `MG-04xx` code and exit code 1;
3. MG-REQ-0455.3: a name is taken when it equals, letter case aside (DuckDB does not tell
   `Nombre` from `nombre`), a raw column of the table that holds another name, a name earlier
   in the same file, or a column Mergus adds (MG-REQ-0457, MG-REQ-0512). A taken name gets
   the raw name `<name>_<n>`, with the smallest `n` from 1 that is not taken; an empty name is
   first read as `column<p>`, `p` its zero-based position in the file. Names are taken in
   this order: the raw columns that exist, then the files in the order of MG-REQ-0452.3,
   each in field order. The report says, for each name given a new raw name this way,
   `<file>: <name> is stored as <raw name>, because <taken name> exists`;
4. MG-REQ-0455.4: the name in the file of each raw column is recorded in `ops.raw_columns`,
   one row per raw column the load gives a name to, written with the load's `ops.loads` row and
   ignored unless that row has `result = 'ok'`: `load_id`, `source` and `table` as in
   `ops.loads`, `raw_name` and `file_name` (`VARCHAR`), the name `rename` or the file gave.
   A raw name once given is held: a later file with the same exact name lands in the same raw
   column, and a raw name with no row holds its own name;
5. MG-REQ-0455.5: `key`, `columns`, `deletes = "column:<name>"` and `[pii]` use raw names,
   written as a quoted TOML string when the name needs it; a `[pii]` key `"<table>.<column>"`
   splits at its first `.`, since a table name has none (MG-REQ-0305); nested `STRUCT` field
   names are kept as in the file.

- Kind: behavior
- Verify: test `mg_req_0455_raw_keeps_file_names`
- Decision: 0075, 0083

### MG-REQ-0456 · Types are inferred once, then held

The type of each raw column MUST be decided on the table's first load and held after it:

1. MG-REQ-0456.1: a column in `columns` takes the declared type in every load;
2. MG-REQ-0456.2: on the first load, every other column takes the narrowest type that DuckDB
   can cast every file's type of that column to without loss, using each file's type from its
   footer (Parquet) or from inference over the whole file (CSV, JSON); a file where the
   column is entirely NULL gives no type; a column with no type from any file is `VARCHAR`;
3. MG-REQ-0456.3: on later loads, CSV and JSON files are read with the raw types; a Parquet
   column whose type casts to the raw type without loss (an integer to a wider integer, `FLOAT`
   to `DOUBLE`, a `DECIMAL` to one with no fewer integer and fraction digits, `DATE` to
   `TIMESTAMP`) is read into it; any other type is an incompatible change (MG-REQ-0407) naming
   the file, the column, the raw type and the file's type;
4. MG-REQ-0456.4: a raw column that a file lacks is NULL in that file's rows, and the report
   lists the file and the columns; a column that raw lacks is an added column (MG-REQ-0407.3)
   that passes through MG-REQ-0406 first.

- Kind: behavior
- Verify: test `mg_req_0456_types_inferred_once_then_held`
- Depends: MG-REQ-0406, MG-REQ-0407, MG-REQ-0511

### MG-REQ-0457 · Rows of a file in raw

Every raw table of a file source MUST have, besides the columns of MG-REQ-0512, `_source_file`
(`VARCHAR`, the relative path) and `_source_row` (`BIGINT`, the record's position in its file,
from 1), and its current table MUST be defined by file:

1. MG-REQ-0457.1: without `key`, the current table holds the rows of the latest read of each
   file still current; this replaces, for file tables, the "rows of the latest load" of
   MG-REQ-0518;
2. MG-REQ-0457.2: with `key`, the current row of a key is the one of the file read last, in the
   order of loads and then of MG-REQ-0452.3; a key twice in one file is the error of
   MG-REQ-0518.3; a key in two files is a new version, not an error;
3. MG-REQ-0457.3: a changed file's earlier rows leave the current table; with `key`, a key whose
   current row came from that file and that its new content lacks is marked deleted;
4. MG-REQ-0457.4: with `vanished = "delete"`, rows whose current version came from a file that
   no longer matches are marked deleted (MG-REQ-0518.2); with `keep`, they stay current.

- Kind: behavior
- Verify: test `mg_req_0457_file_rows_in_raw`
- Depends: MG-REQ-0512, MG-REQ-0518

### MG-REQ-0458 · The file registry

Each file a load considers, except unchanged ones, MUST be one row of `ops.load_files`,
written with the load's `ops.loads` row and ignored unless that row has `result = 'ok'`:

| Column | Type | Value |
|---|---|---|
| `load_id`, `source`, `table` | `VARCHAR` | as in `ops.loads` |
| `path` | `VARCHAR` | relative to `location` |
| `size_bytes`, `rows` | `BIGINT` | as listed; rows read, 0 when not read |
| `modified_at` | `TIMESTAMPTZ` | as listed, UTC, whole seconds |
| `sha256` | `VARCHAR` | lowercase hex; NULL for a vanished file |
| `status` | `VARCHAR` | `read`, `touched`, `duplicate` or `vanished` |
| `duplicate_of` | `VARCHAR` | the path it duplicates, NULL otherwise |
| `dialect` | `VARCHAR` | CSV only: JSON `{delimiter, quote, escape, header, encoding}` used |

- Kind: behavior
- Verify: test `mg_req_0458_file_registry`
- Depends: MG-REQ-0514

### MG-REQ-0459 · Source files are never changed

Mergus MUST open source files read-only and MUST NOT move, rename, delete or write any file or
directory under `location`.

- Kind: behavior
- Verify: test `mg_req_0459_source_files_untouched`
