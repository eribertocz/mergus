---
id: storage-zones
title: Storage zones and the single door to gold
crate: mergus-runtime
phase: "0.3"
status: draft
depends_on: [architecture-boundaries]
---

# Zones

| Zone | Holds | Lifetime | Writes | Reads |
|---|---|---|---|---|
| raw | Extracted data as received | Retention (default 30 days of loads) | Extraction | Models |
| work | Intermediate results of one run, spill files | Deleted when the run ends | Engines | Engines |
| intermediate | Intermediate models with `materialize = true` (MG-REQ-0526) | Until unused for 30 days | Models | Models |
| ops | Ops tables and samples of failing rows | Two-tier retention (`ops/`) | `mergus-ops` | Per permissions |
| gold | Published tables and summaries | Kept while a manifest or the rollback window needs them | Publication only | Executor (pinned), BI |

### MG-REQ-0501 · Separate stores

raw and gold MUST be separate stores, each with its own credentials and retention. A profile
that would place both behind the same credentials MUST be a validation error:

1. MG-REQ-0501.1: with `local` or `shared`, the `location` of raw and of gold MUST differ, and
   neither may lie inside the other;
2. MG-REQ-0501.2: with `cloud`, the `catalog` secret references of raw and of gold MUST
   differ, and so MUST their `location` prefixes;
3. MG-REQ-0501.3: the error names both zones and the shared value, with the next free
   `MG-05xx` code.

- Kind: behavior
- Verify: test `mg_req_0501_raw_and_gold_separate_credentials`
- Decision: 0042

### MG-REQ-0502 · One direction

Data MUST flow only raw → work → gold. No step reads gold to write raw, and only the
publication step writes gold (INV-02). A stored intermediate (MG-REQ-0526) is written from
work and read into work; no step reads gold to write it.

- Kind: behavior
- Verify: test `mg_req_0502_data_flows_one_way`
- Phase: 0.5
- Depends: MG-REQ-0141

### MG-REQ-0503 · Work is ephemeral

The work zone of a run MUST be deleted when the run ends, successfully or not, and at the
start of the next run if a crash left it behind:

1. MG-REQ-0503.1: the work zone of a run is its scratch directory, `.mergus/work/runs/<run_id>/`.
   It is deleted when the run ends, whether it succeeds, fails or is cancelled. At the start of a
   run, every other directory under `.mergus/work/runs/` whose run is not alive (MG-REQ-0503.3)
   is deleted; the directory of a live run is never touched.
2. MG-REQ-0503.2: candidates (`.mergus/work/candidates/`, MG-REQ-0705.1) are not scratch. They
   are kept for resuming, as MG-REQ-0707 says.
3. MG-REQ-0503.3: a run is alive while it holds an exclusive lock on
   `.mergus/work/runs/<run_id>.lock`, taken through the `FileSystem` port before the run creates
   its scratch directory and released after its finalizer (MG-REQ-0709). A run whose lock can be
   taken by another process is not alive; its directory and lock file are then deleted. Two
   runs of one project MAY run at once, and neither deletes what the other uses.

- Kind: behavior
- Verify: test `mg_req_0503_work_zone_cleaned`
- Phase: 0.4
- Decision: 0042

### MG-REQ-0504 · Spill stays local

Spill and temporary files MUST be written only to the configured local `temp_dir`, never to
network storage, and MUST respect `temp_max`.

- Kind: behavior
- Verify: test `mg_req_0504_spill_local_and_bounded`
- Phase: 0.12
- Decision: 0042

### MG-REQ-0526 · Stored intermediates live in the raw store

An intermediate model with `materialize = true` (MG-REQ-0656) MUST be stored in the raw
store, in the schema `intermediate` of the raw catalog, apart from the raw tables. It is as
sensitive as the raw it is computed from, so it shares raw's credentials and encryption
(MG-REQ-0515) and is never in gold, in a manifest or in the catalog given to consumers:

1. MG-REQ-0526.1: its table is `intermediate.<model>__<h>`, where `<h>` is the first 8
   characters of the model's definition hash, computed as MG-REQ-1201.1 says. The model may
   be DuckDB or Polars.
2. MG-REQ-0526.2: the table `intermediate.mergus_stored` has one row per stored table:
   `physical`, `model`, `fingerprint` (MG-REQ-0711), `environment`, `written_at` and
   `used_at`. A table's rows and its row of `mergus_stored` are written in one transaction
   of the catalog, so a stopped run leaves either the former table with its row or the new
   one with its row.
3. MG-REQ-0526.3: a model whose fingerprint equals the `fingerprint` of its row is a `skip`
   step with reason `result_available` (MG-REQ-0744.2); the models that read it read the
   stored table, and the run sets `used_at`. Otherwise the model is computed, and its table
   and its row are replaced.
4. MG-REQ-0526.4: an environment other than `prod` never replaces a table whose row names
   another environment. It reads the table when the fingerprints are equal, and otherwise
   computes the model on the fly and stores nothing.
5. MG-REQ-0526.5: maintenance drops a stored table and its row when `used_at` is more than
   30 days old. A model that loses `materialize = true`, is renamed or is deleted leaves its
   table to that rule. The user never deletes a stored intermediate.
6. MG-REQ-0526.6: the rules of raw tables do not apply to this schema: MG-REQ-0511 to
   MG-REQ-0514, the retention of MG-REQ-0516 and the views of MG-REQ-0518. The raw store
   exists, with this schema, even when every source sets `raw = false` (MG-REQ-0517).
7. MG-REQ-0526.7: when the stored table cannot be written, the model's step fails like any
   failed step (MG-REQ-0706); Mergus never continues as if it were stored.

- Kind: behavior
- Verify: test `mg_req_0526_stored_intermediates_in_raw_store`
- Phase: 0.9
- Decision: 0128
- Depends: MG-REQ-0656, MG-REQ-1201

### MG-REQ-0531 · Intermediates have a catalog of their own

From phase 0.11 the stored intermediates (MG-REQ-0526) MUST live in a DuckLake of their own, `intermediate`, and not in the raw store:

1. MG-REQ-0531.1: it takes its profile and location from `[raw]`, in the folder `intermediate/`, with its own catalog and data key; in
   PostgreSQL, a schema of its own. It exists once a model is stored in it, and a project that stores none has no such store.
2. MG-REQ-0531.2: its earlier versions are no history for anybody: maintenance expires those older than one day and deletes
   their files, whatever the retention of raw.
3. MG-REQ-0531.3: a stored table is `<schema>.<model>__<h>`. The rest of MG-REQ-0526 holds as it is.
4. MG-REQ-0531.4: `mergus migrate` drops the schema `intermediate` of the raw catalog; its tables are computed again when needed.

- Kind: behavior
- Verify: test `mg_req_0531_intermediates_in_their_own_catalog`
- Phase: 0.11
- Depends: MG-REQ-0526, MG-REQ-0389
- Decision: 0196
