---
id: storage-raw
title: The raw layer
crate: mergus-load
phase: "0.3"
status: draft
depends_on: [storage-zones, extract-sources]
---

# Raw

Extraction produces Arrow batches; the storage adapter writes them (MG-REQ-0122).

### MG-REQ-0511 · Native types, never text

Raw tables MUST keep the source's columns with their mapped native types. Rows MUST NOT be
stored as JSON or text blobs, except REST payload fields the user maps that way.

- Kind: behavior
- Verify: test `mg_req_0511_raw_keeps_native_types`

### MG-REQ-0512 · Metadata columns

Every raw table MUST have `_load_id`, `_extracted_at`, `_deleted` and `_deleted_at`:

1. MG-REQ-0512.1: `_load_id` is `VARCHAR`, the load's id in the load registry (MG-REQ-0514, from phase 0.10 MG-REQ-0542);
2. MG-REQ-0512.2: `_extracted_at` is `TIMESTAMPTZ`, in UTC, the time the load's extraction
   started;
3. MG-REQ-0512.3: `_deleted` is a `BOOLEAN` that is never NULL, and `_deleted_at` a
   `TIMESTAMPTZ`, in UTC, NULL unless `_deleted` is true.

- Kind: behavior
- Verify: test `mg_req_0512_raw_metadata_columns`
- Decision: 0044, 0201

### MG-REQ-0513 · Each load is immutable

Each load MUST be an immutable version of the raw table. Versions older than the retention
are expired by maintenance, never by a load.

- Kind: behavior
- Verify: test `mg_req_0513_loads_are_immutable_versions`

### MG-REQ-0514 · Load registry

Every load MUST be recorded in `ops.loads` with `load_id`, source, table, mode, rows,
watermark before and after, duration and result:

| Column | Type | Value |
|---|---|---|
| `load_id` | `VARCHAR` | a UUID version 7, lowercase with hyphens, made by `mergus-load` from the `Clock` and `Random` ports |
| `source` | `VARCHAR` | the source's name |
| `table` | `VARCHAR` | the declared table's name |
| `mode` | `VARCHAR` | `full`, `incremental` or `raw_off` (MG-REQ-0517) |
| `rows` | `BIGINT` | rows read; 0 for a failed load |
| `watermark_before`, `watermark_after` | `VARCHAR` | the text form of the incremental column's value; NULL without `incremental`; equal when the load failed |
| `started_at` | `TIMESTAMPTZ` | the load's `_extracted_at`, in UTC |
| `duration_ms` | `BIGINT` | milliseconds from start to the end of its commit |
| `result` | `VARCHAR` | `ok` or `failed` |
| `error_code` | `VARCHAR` | the `MG-####` code of a failed load, NULL otherwise |
| `deletes_checked_at` | `TIMESTAMPTZ` | when this load ran a `compare` of deletes (MG-REQ-0415.3), NULL otherwise |

1. MG-REQ-0514.1: a failed load, including one refused by MG-REQ-0518.3, is recorded with
   `result = 'failed'`;
2. MG-REQ-0514.2: the row is committed to the ops store after the raw commit, since `[ops]`
   may be another store; a raw version with no registry row is ignored, and the next load
   starts from the last recorded `watermark_after`.

- Until: 0.10 (replaced by MG-REQ-0542, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0514_every_load_registered`
- Decision: 0046, 0047

### MG-REQ-0542 · The mark of a load is kept with its rows

What a load needs to go on, and what tells a finished load from a stopped one, MUST be in the store itself, in the table `mergus.loads`:

1. MG-REQ-0542.1: it has one row for each load, with `load_id`, `connection`, `table`, `mode` (`full` or `incremental`), `rows`, `watermark_before`, `watermark_after`, `started_at`, `duration_ms`, `result` (`ok` or `failed`),
   `error_code` and `deletes_checked_at`, with the types and meaning they had in `ops.loads`. A failed load is a commit of its own. The row that says that a load ended well is written in the same
   transaction as its last rows, so that no moment has one without the other. When a load has several commits, that is the last one, with the current
   table and the deletes; the parts of `<table>__changes` committed before it are of a load that is not finished.
2. MG-REQ-0542.2: readers of `<table>__changes` ignore the rows of a load without that row (MG-REQ-0518.1).
3. MG-REQ-0542.3: the schema `mergus` is of Mergus alone. No command or screen lists its tables as tables of the company.
4. MG-REQ-0542.4: operations keeps a copy for its reports. When they differ, the store is right.

- Kind: behavior
- Verify: test `mg_req_0542_load_mark_written_with_its_rows`
- Phase: 0.10
- Depends: MG-REQ-0465, MG-REQ-0518, MG-REQ-0532
- Decision: 0200, 0201

### MG-REQ-0515 · Raw is encrypted

Raw MUST be stored encrypted at rest using the storage's encryption mode, DuckLake encrypted
mode for the MVP:

1. MG-REQ-0515.1: the raw DuckLake catalog is created with the `ENCRYPTED` attach option, so
   every Parquet data and delete file is encrypted with a key DuckLake generates per file and
   keeps in the catalog;
2. MG-REQ-0515.2: because the catalog holds the keys, it is protected as a secret: its
   credentials are those of the raw zone (MG-REQ-0501), resolved by `mergus-security`, and a
   local catalog file is never placed inside the project folder: a `local` or `shared` raw
   catalog whose path resolves inside the project root is refused before anything is attached,
   with a typed error (`MG-05xx`) naming the path and suggesting a directory outside the
   project;
3. MG-REQ-0515.3: attaching an existing raw catalog that is not encrypted fails with a typed
   error (`MG-05xx`) naming the catalog; Mergus never writes raw unencrypted. From phase 0.13 the company decides it (MG-REQ-0541.3).

- Until: 0.10 (replaced by MG-REQ-0543, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0515_raw_encrypted_at_rest`
- Decision: 0041, 0044
- Decision: 0041

### MG-REQ-0516 · Raw retention

Raw retention MUST default to 30 days of loads and be configurable per source. History tables
rebuilt from raw can only recover changes inside this retention.

- Until: 0.10 (replaced by MG-REQ-0545, decision 0200)
- Kind: behavior

1. MG-REQ-0516.1: the retention is measured in calendar days from each version's commit
   time;
2. MG-REQ-0516.2: the sources share the raw catalog, so maintenance expires it with the
   longest retention among its sources; a source with a shorter retention keeps its versions
   that long, and `plan` shows the retention in effect.

- Verify: test `mg_req_0516_raw_retention_default_and_override`
- Decision: 0046

### MG-REQ-0517 · Raw can be turned off per source

Until phase 0.10, a source MAY set `raw = false`; its models then read the source in the same run and cannot
be reprocessed without the source. The choice MUST be recorded and shown by `plan`.

- Until: 0.10 (replaced by nothing: everything that enters lands in raw, decision 0200)
- Kind: behavior

1. MG-REQ-0517.1: each extraction of such a source records a row in `ops.loads` with
   `mode = 'raw_off'`, `rows` 0 and both watermarks NULL, and writes nothing to raw. A model
   reads the source under `raw.<source>__<table>` with the source's columns only, without the
   metadata columns of raw;
2. MG-REQ-0517.2: the human output of `plan` lists only the sources with `raw = false`, one
   line each: `source <name>: raw = false`; the plan's JSON output shows it when the plan
   contract gains the field, in a later phase.

- Verify: test `mg_req_0517_raw_off_is_recorded`
- Decision: 0046

### MG-REQ-0518 · Current and changes views

`raw.<source>__<table>` MUST show only current, not deleted rows per key (for tables without
`key`, the rows of the latest load); from phase 0.10 the names are those of MG-REQ-0387.2;
`raw.<source>__<table>__changes` MUST show every version and detected delete.

1. MG-REQ-0518.1: both are tables of the raw catalog, written through the storage adapter: a
   load appends its rows to `__changes` (one commit per chunk, MG-REQ-0418.1) and its last
   commit brings the current table up to date: whole (`replace`), or from phase 0.9 only the
   keys the load touched (MG-REQ-0460.4); readers of `__changes` ignore the rows of a
   `load_id` with no `ops.loads` row whose `result` is `ok` (from phase 0.10 with no mark in raw, MG-REQ-0542), so no reader sees a load in part. From phase 0.10 a load is one commit
   (MG-REQ-0469), and there is none in part;
2. MG-REQ-0518.2: a detected delete is a row of `__changes` with the last known values of the
   deleted row, `_deleted` true, and the `_load_id` and `_extracted_at` of the load that
   detected it, with `_deleted_at` equal to that `_extracted_at`;
3. MG-REQ-0518.3: a load that returns the same key twice fails with a typed error
   (`MG-05xx`) naming the source, the table and the key, and writes nothing; for a load read
   in chunks the key is checked across all its chunks, and the load is recorded `failed`, so
   readers ignore the chunks it already committed.

- Kind: behavior
- Verify: test `mg_req_0518_current_and_changes_views`
- Decision: 0044, 0047, 0049, 0201
- Depends: MG-REQ-0403
