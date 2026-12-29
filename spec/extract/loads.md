---
id: extract-loads
title: Full and incremental loads, deletes and resuming
crate: mergus-source
phase: "0.3"
status: draft
depends_on: [extract-sources]
---

# Loads

| Table option | Values | Default |
|---|---|---|
| `incremental` | column name | none (full load) |
| `key` | column or list | none |
| `overlap` | duration | source `overlap`, else `1h` |
| `deletes` | `{ column = "<name>" }` (MG-REQ-0384) \| `compare` \| `none` | none |
| `delete_check` | `every_run` \| `hourly` \| `daily` \| `weekly` | `daily` |
| `delete_window` | duration | whole table |

CDC sources come in phase 1.3 (`roadmap.md`). Their principle is fixed now (decision 0034):
the user declares freshness (`fresh`), not the capture mechanism, so a declared `copy` source
can move to CDC without changing its models or their `fresh`.

### MG-REQ-0411 · Full load by default

A table without `incremental` MUST be loaded completely on every extraction.

- Kind: behavior
- Verify: test `mg_req_0411_full_load_without_incremental`

### MG-REQ-0412 · Incremental with overlap

An incremental table MUST read rows whose incremental column is greater than or equal to
`watermark − overlap`, and MUST remove duplicates by `key` so that rows re-read in the
overlap are not duplicated.

1. MG-REQ-0412.1: the watermark is the largest non-NULL incremental value among a load's
   committed rows, and from phase 0.10 the bound of MG-REQ-0465 instead; rows with a NULL
   incremental value are loaded and do not move it, and a
   load with no non-NULL value keeps the previous watermark; after the first load, rows whose
   incremental value is NULL are read again only by a full load;
2. MG-REQ-0412.2: `overlap` is subtracted only from `DATE`, `TIMESTAMP` (read as UTC) and
   `TIMESTAMPTZ` columns, from a `DATE` column as whole days, the overlap rounded up to the
   next day; any other incremental column is read from `>= watermark`;
3. MG-REQ-0412.3: a re-read row whose source columns equal the current row of its key is not
   appended to `__changes` again; a row that changed is a new version.

- Kind: behavior
- Verify: test `mg_req_0412_overlap_rereads_without_duplicates`
- Decision: 0047, 0049

### MG-REQ-0413 · Watermark moves only after commit

The watermark of a table MUST advance only after the extracted rows are committed to raw.
It is stored as `watermark_after` of the registry of loads (MG-REQ-0514, from phase 0.10 `mergus.loads`, MG-REQ-0542), in the text DuckDB gives for
`CAST(value AS VARCHAR)`, and is cast back to the column's type to read.

- Kind: behavior
- Verify: test `mg_req_0413_watermark_after_commit`
- Decision: 0047, 0049, 0201
- Depends: MG-REQ-0143

### MG-REQ-0414 · Incremental needs a key

An incremental table without `key` MUST be a validation error.

- Kind: behavior
- Verify: test `mg_req_0414_incremental_requires_key`

### MG-REQ-0415 · Delete policies

Deletes MUST be detected as declared: `column:<name>` maps the source's logical-delete
column to `_deleted`; `compare` reads only the key columns at the `delete_check` frequency,
within `delete_window` if set, and marks missing keys `_deleted = true`; `none` detects
nothing. Detection time is stored in `_deleted_at`.

1. MG-REQ-0415.1: with no `deletes`, nothing is detected, as with `none`;
2. MG-REQ-0415.2: `column:<name>` treats `true`, or any non-NULL value of a non-boolean column,
   as deleted; the column stays in raw; a deleted row leaves the current table and is
   appended to `__changes` as MG-REQ-0518.2 says; a source without the column fails with a
   typed error (`MG-04xx`);
3. MG-REQ-0415.3: `compare` is due when `delete_check` is `every_run`, or when 1 hour, 24 hours
   or 7 days have passed since the last compare of the table, the latest non-NULL
   `deletes_checked_at` of its `ops.loads` rows; `delete_window` filters the incremental column
   on both sides; `_deleted_at` is the load's `_extracted_at` (MG-REQ-0518.2);
4. MG-REQ-0415.4: `mergus validate` refuses, with a typed error (`MG-04xx`), `compare` on a
   table without `key`, and `delete_window` on a table without `incremental`; a `delete_window`
   whose `incremental` column is not a date or time type is refused with the same error when
   the table is first read, since only the source knows the type; a delete detected for a key
   that is not current is ignored.

- Kind: behavior
- Verify: test `mg_req_0415_delete_policies`
- Decision: 0047, 0049

### MG-REQ-0416 · Missing delete policy warns

An incremental table without `deletes` MUST produce a validation warning stating that
deletes in the source will not be seen.

- Kind: behavior
- Verify: test `mg_req_0416_missing_delete_policy_warns`

### MG-REQ-0417 · Keyset chunks

Large reads MUST use keyset pagination (`WHERE key > last ORDER BY key LIMIT n`), never
`OFFSET`, with short transactions.

1. MG-REQ-0417.1: from phase 0.8, before the first chunk of a keyed read, Mergus MUST count the
   source rows in which any key column is NULL, in the same snapshot as the read
   (MG-REQ-0419). When the count is not zero the load MUST stop before committing anything,
   with an error with the next free `MG-04xx` code, exit code 1, not retryable, that names the
   source, the table, the key columns and the count, never a value. Keyset pagination never
   reaches such rows, so loading the others would lose them silently.
2. MG-REQ-0417.2: the error's fix names the two remedies: a key whose columns are never NULL,
   or no `key`, so that the table loads whole (MG-REQ-0469.3).

- Kind: behavior
- Verify: test `mg_req_0417_keyset_pagination`
- Decision: 0201

### MG-REQ-0418 · Resume from the last chunk

An interrupted extraction MUST resume from the last committed chunk, producing exactly the
rows of an uninterrupted extraction (INV-04).

1. MG-REQ-0418.1: each chunk of a load is a commit that appends to `__changes` with the load's
   `load_id` and `_extracted_at`; the load's last commit brings the current table up to date
   with its rows (MG-REQ-0518.1), and only then is its `ops.loads` row written;
2. MG-REQ-0418.2: a `load_id` found in `__changes` with no `ops.loads` row is unfinished; the
   next extraction of that table resumes it with the same `load_id`, after the largest key
   it holds; it is not recorded as failed; when its last commit was already made, the next
   extraction only writes its `ops.loads` row;
3. MG-REQ-0418.3: a table without `key` cannot resume by chunk: its unfinished rows are
   ignored by every reader and it is read again whole.

- Until: 0.10 (replaced by MG-REQ-0469, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0418_extraction_resumes_from_last_chunk`
- Decision: 0047, 0049
- Depends: MG-REQ-0143

### MG-REQ-0419 · Consistent snapshot across tables

Tables of one database source MUST be read from the same point in time when the source
supports shared snapshots (PostgreSQL exported snapshots). Otherwise the time of each
table's read MUST be recorded and the run report MUST show the spread.

1. MG-REQ-0419.1: the read of a table runs from the start of its first statement to the end
   of its last one; both times are recorded, in UTC;
2. MG-REQ-0419.2: the spread of a source is the latest end minus the earliest start of its
   tables' reads;
3. MG-REQ-0419.3: through the DuckDB `postgres` extension of phase 0.3, no official page
   documents a snapshot shared by several attached tables, so PostgreSQL sources record times
   and spread.

- Kind: behavior
- Verify: test `mg_req_0419_tables_share_one_snapshot`
- Decision: 0045

### MG-REQ-0420 · Very late rows are reported

Rows arriving with an incremental value older than `watermark − overlap` MUST be counted and
reported with the suggested `mergus backfill` command.

1. MG-REQ-0420.1: very late rows are found by a `compare` of the table: source keys absent
   from raw whose incremental value is older than `watermark − overlap`; they are counted, not
   loaded;
2. MG-REQ-0420.2: a count above zero is a warning with its own `MG-04xx` code that never
   changes the exit code: `table <source>.<table>: <n> rows older than <since> arrived late;
   run mergus backfill --source <source> --table <table> --from <oldest>`; the command is
   specified with backfill of raw in a later phase.

- Kind: behavior
- Verify: test `mg_req_0420_very_late_rows_reported`
- Decision: 0047, 0049

### MG-REQ-0460 · Loads filter in the database

From phase 0.9, the rows a load reads back from raw (its change history, the current rows,
the rows of one load) MUST be selected by SQL predicates on the raw tables (`load_id`, key
ranges, the last committed key), never by reading a whole table and filtering it in memory:

1. MG-REQ-0460.1: the memory a chunked load holds is bounded by its chunk size
   (MG-REQ-0417), whatever the length of the table's history;
2. MG-REQ-0460.2: the work of one load grows with the rows it reads from the source and the
   rows it matches, not with the number of earlier loads; a test runs 50 incremental loads of
   one chunk each and fails when the last load reads more than twice the rows of the first.
   Loads that reach a due `compare` are outside this point: it reads every key by definition;
3. MG-REQ-0460.3: a due `compare` (MG-REQ-0415.3) writes the source's keys to work as it reads
   them, and DuckDB finds there the deleted keys and the very late ones (MG-REQ-0420) against the
   current table, within the memory limit. No key set is held in Mergus's memory;
4. MG-REQ-0460.4: the last commit of a load changes only the current rows whose keys the load
   touched, with the forms of MG-REQ-0285.2. A table without `key` is replaced whole.

- Kind: behavior
- Verify: test `mg_req_0460_loads_filter_in_sql`
- Phase: 0.9
- Depends: MG-REQ-0417, MG-REQ-0418, MG-REQ-0285
- Decision: 0118

### MG-REQ-0465 · No change is lost while a load reads

The watermark an incremental load leaves MUST never pass what its source held when the load began,
however long the load takes and however often it is interrupted:

1. MG-REQ-0465.1: before its first chunk, in a statement of its own, the load asks the source for the
   largest non-NULL value of the incremental column: that is its bound. It is written in the work folder
   before the first part of the load (MG-REQ-0469.2), and a load that changes nothing commits nothing to raw (MG-REQ-1355.2);
2. MG-REQ-0465.2: `watermark_after` is that bound, whatever values its rows hold. A source with no
   non-NULL value keeps the previous watermark. The bound comes from the source, never from a
   clock, so it is right for dates and for numbers alike;
3. MG-REQ-0465.3: a resumed load (MG-REQ-0469.2) keeps the bound of its beginning.
   One whose source had no value has none, and ends with the previous watermark;
4. MG-REQ-0465.4: a row read above the bound is kept, and the next load reads it again without
   duplicating it (MG-REQ-0412.3);
5. MG-REQ-0465.5: a bound counts only for the load it was asked for, and while the declared incremental column is the same. When that changed, the load begins again.

A change that the source commits later with a value below the bound is found only inside `overlap`.

- Kind: behavior
- Phase: 0.10
- Verify: test `mg_req_0465_change_during_a_load_is_not_lost`
- Depends: MG-REQ-0412, MG-REQ-0469
- Decision: 0173, 0178, 0201

### MG-REQ-0469 · A load is one commit

Each load of a table MUST enter the store in one transaction, with its changes, its current rows and its mark (MG-REQ-0542), so that nobody ever sees a table half loaded:

1. MG-REQ-0469.1: until then what was read is outside the store, in files of the work folder (MG-REQ-0540). A load that fails or is stopped leaves the table as it was.
2. MG-REQ-0469.2: a table with `key` is read by parts, each written whole or not at all, and a load that was interrupted goes on after the last one (INV-04), with the same `load_id` and the bound of MG-REQ-0465. Nothing
   read is asked for again.
3. MG-REQ-0469.3: a table without `key` begins again, because nothing says where it stopped. `validate` says so once for a table that takes long.
4. MG-REQ-0469.4: the files go when the load is in the store, when its table is no longer declared, or when the declaration of the table changed what is read. Losing them only makes the load begin again.
5. MG-REQ-0469.5: before it reads, a load checks that the disk has the room of its estimate, and says what is missing.

- Kind: behavior
- Verify: test `mg_req_0469_load_enters_in_one_commit`
- Phase: 0.10
- Depends: MG-REQ-0465, MG-REQ-0540, MG-REQ-0542
- Decision: 0201
