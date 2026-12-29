---
id: contracts-ops-tables
title: Ops tables as a public contract
crate: mergus-ops
phase: "0.7"
status: draft
depends_on: [contracts-overview]
---

# Ops tables

Mergus describes its own work in tables of the `ops` schema, readable with SQL by users, BI
tools and Menura's monitoring. Their columns are listed in section 2; this file is the
contract `mergus_ops`, version `1.0.0`.

From phase 0.10 it is the contract `mergus_operations`, version `1.0.0` (MG-REQ-0536): the same tables and columns without the prefix `ops`, and without `failing_rows` (MG-REQ-0536.3). It has four more, that hold
the exact text of what was a file: `journal` (`run_id`, `line_number`, `line`), `reports` (`run_id`, `environment`, `report`), `schedule` (`environment`, `state`) and `audit_log` (`line_number`, `line`). In SQLite a
`TIMESTAMP` or a `DATE` is text, such as `2026-01-01 00:00:00.123456`, because SQLite has neither type.

## 1. Tables

| Table | One row per |
|---|---|
| `ops.runs` | Run: status, duration, environment, trigger, published manifest |
| `ops.steps` | Step or segment: rows, bytes, duration, memory, spill, engine |
| `ops.quality` | Test, monitor or integrity check result |
| `ops.profiles` | Column profile per data version |
| `ops.lineage` | Table and column lineage per version |
| `ops.alerts` | Alert: open, resolved, recipients |
| `ops.incidents` | Incident: cause, affected tables, owner, state |
| `ops.loads` | Extraction load: source, mode, rows, watermark, result |
| `ops.failing_rows` | Sampled failing row of a test (MG-REQ-0815) |
| `ops.daily_summary` | Day and model, or day and the whole project (MG-REQ-1104) |
| `ops.contract` | One row: the contract name and version |

## 2. Columns

Types are DuckDB types. Every timestamp is a `TIMESTAMP` in UTC from the `Clock` port. A
column marked `?` may be null; every other column is never null. A `JSON` column holds the
text of a JSON value, stored as `VARCHAR`.

| Table | Columns |
|---|---|
| `ops.runs` | `run_id VARCHAR`, `command VARCHAR`, `environment VARCHAR`, `actor_id VARCHAR?`, `actor_kind VARCHAR?`, `started_at TIMESTAMP`, `finished_at TIMESTAMP?`, `duration_ms BIGINT?`, `status VARCHAR`, `exit_code INTEGER?`, `manifest_id VARCHAR?` |
| `ops.steps` | `run_id VARCHAR`, `step_id VARCHAR`, `model VARCHAR`, `engine VARCHAR`, `status VARCHAR`, `rows BIGINT?`, `bytes BIGINT?`, `duration_ms BIGINT?`, `peak_memory_bytes BIGINT?`, `spill_bytes BIGINT?`, `started_at TIMESTAMP`, `finished_at TIMESTAMP?` |
| `ops.quality` | `run_id VARCHAR`, `model VARCHAR`, `test VARCHAR`, `kind VARCHAR`, `status VARCHAR`, `failing_rows BIGINT?`, `measured BIGINT?`, `recorded_at TIMESTAMP` |
| `ops.profiles` | `run_id VARCHAR`, `model VARCHAR`, `column_name VARCHAR`, `scope VARCHAR`, `row_count BIGINT`, `null_count BIGINT`, `null_ratio DOUBLE`, `distinct_count BIGINT`, `min_value VARCHAR?`, `max_value VARCHAR?`, `recorded_at TIMESTAMP` |
| `ops.lineage` | `run_id VARCHAR`, `model VARCHAR`, `column_name VARCHAR?`, `input_table VARCHAR`, `input_column VARCHAR?`, `recorded_at TIMESTAMP` |
| `ops.alerts` | `alert_id VARCHAR`, `run_id VARCHAR`, `kind VARCHAR`, `model VARCHAR?`, `message VARCHAR`, `recipients JSON`, `opened_at TIMESTAMP`, `resolved_at TIMESTAMP?`, `environment VARCHAR?` |
| `ops.incidents` | `incident_id VARCHAR`, `run_id VARCHAR`, `code VARCHAR`, `cause VARCHAR`, `affected_tables JSON`, `owner VARCHAR?`, `state VARCHAR`, `opened_at TIMESTAMP`, `resolved_at TIMESTAMP?`, `environment VARCHAR?` |
| `ops.loads` | `run_id VARCHAR`, `source VARCHAR`, `table_name VARCHAR`, `mode VARCHAR`, `rows BIGINT?`, `watermark VARCHAR?`, `status VARCHAR`, `started_at TIMESTAMP`, `finished_at TIMESTAMP?` |
| `ops.failing_rows` | `run_id VARCHAR`, `model VARCHAR`, `test VARCHAR`, `row_number INTEGER`, `row JSON`, `recorded_at TIMESTAMP` |
| `ops.daily_summary` | `day DATE`, `model VARCHAR`, `runs BIGINT`, `succeeded BIGINT`, `duration_ms BIGINT`, `rows BIGINT`, `tests_passed BIGINT`, `tests_warned BIGINT`, `tests_failed BIGINT` |
| `ops.contract` | `contract VARCHAR`, `version VARCHAR` |

From phase 0.8, `mergus_ops` is version `1.1.0`: it adds `environment` to `ops.alerts` and
`ops.incidents` as their last column, null only for an `MG-1101` incident (MG-REQ-0277.2).

Values with a fixed vocabulary:

- `ops.runs.status`: the `status` of the run's `run_finished` event, or `crashed` when the
  journal of the run has no `run_finished` (MG-REQ-1102.4).
- `ops.steps.status`, `ops.quality.status`: the `status` of the `step_finished` or
  `quality_result` event; a monitor is `passed`, `warned` or `skipped` (MG-REQ-0817).
- `ops.quality.kind`: `test`, `monitor` or `integrity`.
- `ops.profiles.scope`: `full`, or `periods` when only the periods the run computed were
  profiled (MG-REQ-0814).
- `ops.incidents.state`: `open` or `resolved`.
- `ops.loads`: one row per row of the load registry (MG-REQ-0514) that a run writes, journaled
  as a `load` line (MG-REQ-1102.2) once that registry row is committed. `source`, `mode`,
  `rows` and `started_at` are the registry's; `table_name` is its `table`; `watermark` is its
  `watermark_after`; `status` is `succeeded` for `result` `ok` and `failed` for `failed`;
  `finished_at` is `started_at` plus `duration_ms`.
- `ops.daily_summary.model`: a model name, or `*` for the row of the whole project.

A table filled by a later issue or phase exists from the start, with no rows until then.

### MG-REQ-0275 · Ops tables follow their schema

Each ops table MUST have exactly the columns, types and nullability of section 2, in that
order. Adding a column
is a minor change; removing, renaming or retyping one is a major change of the ops contract.

- Kind: behavior
- Verify: test `mg_req_0275_ops_tables_match_schema`
- Decision: 0091

### MG-REQ-0276 · Ops never hold secrets or raw values of PII

Ops tables MUST NOT contain secret values or values of columns labelled `pii` other than their
pseudonymized form. A profile's `min_value` and `max_value` are null for a column labelled
`pii` or `pseudonymized` (MG-REQ-0818.3).

- Kind: behavior
- Verify: test `mg_req_0276_ops_tables_hold_no_secret_or_pii`
- Depends: MG-REQ-0145

### MG-REQ-0277 · Ops writes never block a publication

A failure to write ops rows MUST raise an incident but MUST NOT change the outcome of the run
or its publication:

1. MG-REQ-0277.1: when the finalizer cannot load a journal into the ops tables (the file is
   locked by another process, the disk is full, any other error), it keeps the journal file,
   emits a `diagnostic` warning `MG-1101` naming the journal and the cause, and leaves the
   exit code and the publication of the run unchanged;
2. MG-REQ-0277.2: the incident is an `ops.incidents` row with `code` `MG-1101`, the cause,
   `affected_tables` the ops tables not written, `state` `open`, written when a later run
   loads the kept journal (MG-REQ-1102.4).

- Kind: behavior
- Verify: test `mg_req_0277_ops_failure_does_not_block_publication`
- Decision: 0091

### MG-REQ-0278 · Where the ops tables live

The ops tables MUST be the schema `ops` of one DuckDB database file, `ops.duckdb`, written
only by `mergus-ops`:

1. MG-REQ-0278.1: the file lies in the `location` of `[ops]` when its `profile` is `local` or
   `shared`, and in `.mergus/ops/` under the project root when `[ops]` is absent or its
   `profile` is `cloud` (until phase 0.13 adds a remote ops store);
2. MG-REQ-0278.2: `mergus-ops` creates the file, the schema and every table of section 2 when
   they are missing, only for a command that writes a journal or `ops` rows (MG-REQ-1102.1),
   and writes the one row of `ops.contract` (`mergus_ops` and its version);
3. MG-REQ-0278.3: the ops database is not storage in the sense of MG-REQ-0122: no adapter and
   no other crate writes it, and gold never reads it.

- Until: 0.10 (replaced by MG-REQ-0536, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0278_ops_database_location`
- Decision: 0091, 0197
