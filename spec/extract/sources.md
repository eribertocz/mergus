---
id: extract-sources
title: Declaring sources in sources/<name>.toml
crate: mergus-source
phase: "0.3"
status: draft
depends_on: [project-layout, project-project-toml]
---

# Sources

```toml
# sources/erp.toml
kind = "database"                 # database | files | rest
mode = "copy"                     # copy | connect | live
connection = { secret = "erp" }
replica = { secret = "erp_replica" }    # optional
overlap = "1 hour"

[tables.sales]
key = "sale_id"
incremental = "updated_at"
deletes = "compare"
delete_check = "daily"
delete_window = "90 days"
```

| Mode | For | Effect |
|---|---|---|
| `copy` (default) | Raw operational data | Extracted into raw |
| `connect`, until phase 0.10 (MG-REQ-0466.2) | Clean, versioned tables (DuckLake, Iceberg, Delta) | Read in place, pinned by version |
| `live`, until phase 0.10 (MG-REQ-0466.2) | Clean tables without versions, on an analytical engine only (MG-REQ-0409) | Queried by the executor at read time |

### MG-REQ-0401 · Source kinds

A source MUST declare `kind` as `database` (read by DuckDB, MG-REQ-0196), `files` (Parquet, CSV, JSON on a
file system or object store) or `rest` (`extract/rest.md`), and from phase 0.10 `python` (`extract/python.md`). Other kinds are an error.

- Kind: behavior
- Verify: test `mg_req_0401_source_kind_required`

### MG-REQ-0402 · Tables are declared

Only tables listed under `[tables.<name>]` MUST be extracted. `mergus add source --from <url>`
MAY list the source's tables and write their sections, but Mergus never extracts an
undeclared table.

- Kind: behavior
- Verify: test `mg_req_0402_undeclared_tables_not_extracted`

### MG-REQ-0403 · Raw names

Each declared table MUST land as `raw.<source>__<table>` (current rows) with
`raw.<source>__<table>__changes` (every version and detected delete).

- Until: 0.10 (replaced by MG-REQ-0388, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0403_raw_table_names`

### MG-REQ-0404 · Only needed columns and rows travel

Extraction MUST push down to the source the column list used by the project and the
incremental filter, so that unused columns and old rows are not transferred.

- Kind: behavior
- Verify: test `mg_req_0404_projection_and_filter_pushed_down`

### MG-REQ-0405 · Connect and live never copy

Sources in `connect` or `live` mode MUST NOT be copied into raw. `connect` tables are pinned
by version in the manifest; `live` tables are marked live in the manifest and never get
summaries. Extraction of such a source returns no table and reads nothing; it is not an error.

- Until: 0.10 (replaced by MG-REQ-0466, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0405_connect_and_live_not_copied`
- Decision: 0045

### MG-REQ-0406 · New source columns that look personal wait for a decision

On every extraction, a column that raw does not have yet (every column at a table's first
load) and that has no `[pii]` decision MUST pass through the PII detector (`security/pii.md`).
If it looks personal, it MUST NOT reach raw until it is classified; extraction of the other
columns continues and an incident lists it with the `[pii]` lines that would classify it, one
per decision, to add to `sources/<source>.toml`. If it does not look personal, it passes with
a notice in the report.

1. MG-REQ-0406.1: the name is checked first, and a column its name flags is never read.
   Otherwise its sample (MG-REQ-1032) is the first 100 non-null values of the column among the
   rows this extraction reads of the table, in the order it reads them, held in memory only; a
   column its sample flags is removed from every batch before anything is written. When the
   extraction reads no row, the sample is empty and the name alone decides;
2. MG-REQ-0406.2: the incident is a warning with its own next free `MG-10xx` code that never
   changes the exit code, one per held column, in the run report after the table's load:
   `table <source>.<table>: column <column> looks personal (<kind>) and was not loaded; add one
   of these lines under [pii] in sources/<source>.toml:`, then one line per decision:
   `"<table>.<column>" = "block"`, `"<table>.<column>" = "pseudonymize"`,
   `"<table>.<column>" = { allow = true, reason = "<why>" }` and
   `"<table>.<column>" = { none = true, reason = "<why>" }`. `<kind>` is what the detector
   found: `email`, `phone`, `document`, `iban`, `card`, `name` or `address`;
3. MG-REQ-0406.3: the notice is a line of the run report, one per column that passes, except
   at a table's first load: `table <source>.<table>: new column <column> passed the PII
   detector`;
4. MG-REQ-0406.4: nothing is stored: a held column is checked again on every extraction until
   it has a decision, and a column raw already has is never held by the detector;
5. MG-REQ-0406.5: this holds for database and file sources alike;
6. MG-REQ-0406.6: a flagged column that is the table's `key`, its `incremental` column or its
   `deletes = "column:<name>"` column is not held, because the table cannot load without it:
   the table stops before anything of it is written, with its own next free `MG-10xx` code and
   exit code 1, naming the table and the column, with the fix to add under `[pii]` in
   `sources/<source>.toml` one of the two decisions such a column takes (MG-REQ-1031.4):
   `"<table>.<column>" = { allow = true, reason = "<why>" }` or
   `"<table>.<column>" = { none = true, reason = "<why>" }`. The other tables of the source
   load.

- Kind: behavior
- Verify: test `mg_req_0406_suspected_pii_column_held`
- Phase: 0.6
- Depends: MG-REQ-1032
- Decision: 0084

### MG-REQ-0407 · Breaking source changes stop the table

A dropped column, a renamed column or an incompatible type change in a source table MUST stop
the extraction of that table with a typed error naming the column, the old and the new type.

1. MG-REQ-0407.1: in phase 0.3 every change of a column's type is incompatible; widenings
   that raw can follow come with schema evolution in a later phase;
2. MG-REQ-0407.2: a column of the last load that is missing from the source is reported as
   "dropped or renamed", with no new type; Mergus does not guess renames;
3. MG-REQ-0407.3: an added column is not a breaking change.

- Kind: behavior
- Verify: test `mg_req_0407_breaking_source_change_stops_table`
- Decision: 0045

### MG-REQ-0408 · Source column names DuckDB cannot tell apart

A database source table whose columns include two names equal but for letter case MUST be
copied into raw with the later one numbered as MG-REQ-0455.3 numbers the names of a file:
columns taken in the order the source describes them, the first kept as written, the next
`<name>_<n>` with the smallest free `n`, the name held for later loads, and the report line
`<table>: <name> is stored as <raw name>, because <taken name> exists`. Extraction reads each
column by its exact quoted name.

- Kind: behavior
- Phase: 0.6
- Verify: test `mg_req_0408_source_columns_equal_but_for_case_numbered`
- Decision: 0075

### MG-REQ-0409 · Connect and live only on analytical engines

A source in `connect` or `live` mode, and every source of `kind = "database"`, MUST declare
`engine`, checked against an allowlist. From phase 0.10 only .4 holds (MG-REQ-0466.2):

1. MG-REQ-0409.1: `live`: `duckdb`, `ducklake`, `clickhouse`, `iceberg`, `delta` or
   `parquet`;
2. MG-REQ-0409.2: `connect`: `ducklake`, `iceberg` or `delta`, the formats with native
   versions that `connect` pins;
3. MG-REQ-0409.3: any other engine for `connect` or `live`, transactional databases and
   unknown engines included, MUST be a validation error whose fix suggests `mode = "copy"`
   with `fresh` on the models that need current data;
4. MG-REQ-0409.4: in a `copy` source of `kind = "database"`, `engine` names the database and
   MUST be one Mergus reads (MG-REQ-0196): `postgresql` or `duckdb`. A `copy` source of
   another kind MUST NOT set `engine`.

A query of the executor therefore never reaches a transactional database: those are read
only by extraction, under `extract/source-care.md`.

- Kind: behavior
- Verify: test `mg_req_0409_live_and_connect_only_on_analytical_engines`
- Depends: MG-REQ-0376, MG-REQ-0405
- Decision: 0034, 0036, 0040

### MG-REQ-0410 · The connected engine matches the declared one

Each time Mergus connects to a `connect` or `live` source, to read a table's schema or pin its
version, it MUST identify the engine that answers, from the driver, the protocol or the
table's metadata, before reading any data. If it differs from the declared `engine`, the
source MUST fail with a typed error that names the source, the declared engine and the
detected one, with exit code 1 and no data read. An engine that cannot be identified counts
as different. A DuckDB file is identified by its attach without a `TYPE`, which DuckDB refuses
for a file of another format, and the bundled DuckDB's version is recorded in the load
registry. PostgreSQL is identified by `SELECT version()` sent through `postgres_query`, whose
answer MUST start with `PostgreSQL`; the answer is recorded. A remote DuckDB reached over Quack is identified by its `whoami()`
macro, whose `duckdb_version` key is recorded; because a server MAY override those keys, the
result identifies the engine but does not authenticate it (decision 0036). From phase 0.10 this is of the databases
of MG-REQ-0409.4, and no DuckDB is reached over Quack.

- Kind: behavior
- Verify: test `mg_req_0410_connected_engine_matches_declared`
- Depends: MG-REQ-0409
- Decision: 0034, 0036, 0040

### MG-REQ-0421 · DuckDB files as sources

A source with `kind = "database"` and `engine = "duckdb"` MUST read the `.duckdb` file at
`location` through the `Database` port, which attaches it with `ATTACH '<location>'
(READ_ONLY)` (MG-REQ-0196.1), so Mergus never writes to it. With `mode = "copy"` its declared
tables are extracted into raw like any database source. With `mode = "live"` the executor
reads the file at query time (MG-REQ-0405, level F). Each file is one source: data kept in
one file per year is declared as one source per file.

- Kind: behavior
- Verify: test `mg_req_0421_duckdb_file_read_only`
- Phase: 0.3
- Depends: MG-REQ-0196, MG-REQ-0409
- Decision: 0036, 0040
