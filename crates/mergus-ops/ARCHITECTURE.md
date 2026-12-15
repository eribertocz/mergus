# mergus-ops architecture

## Main types

| Type | Role |
|---|---|
| `OpsSettings` | The ops directory and the retention of a project (MG-REQ-0278.1, MG-REQ-1104.1) |
| `Journal`, `LineKind` | The journal of a run and the kinds of its lines (MG-REQ-1102.2) |
| `JournalLines` | A journal read back: its run, its lines, its `ops.runs` row |
| `OpsStore` | A connection to `ops.duckdb`, with the schema and tables created (MG-REQ-0278.2) |
| `tables` | The tables of the contract `mergus_ops` 1.0.0: columns, types, nullability |
| `prepare`, `Prepared` | The finalizer's load and retention, in a transaction the caller commits |
| `recover`, `Recovery` | Loads the journals other runs left (MG-REQ-1102.4) |
| `clean` | Deletes a loaded journal and the log files of expired runs |
| `Log`, `Name`, `Code`, `Field`, `Level` | The typed logging API (MG-REQ-1103) |
| `run_report`, `write_report`, `Planned` | The run report and what it takes from the plan (MG-REQ-1106) |
| `load_incident` | The `ops.incidents` row of a journal not loaded (MG-REQ-0277.2) |
| `lineage`, `Traced`, `Direction`, `Lineage` | The lineage of a model or a column with the version of each node (MG-REQ-1122) |
| `append_audit`, `AuditEntry` | Appends one hash-chained entry to `audit.jsonl` (MG-REQ-1054, MG-REQ-1055) |
| `OpsError` | File, database, journal, secret leak and log value failures |

## Data flow

1. At the start of a command, the caller builds `OpsSettings` from the project root and
   `project.toml`, calls `recover`, then creates its `Journal` and its `Log`.
2. Every event and ops row is appended to the journal, then printed or acted on.
3. At the end, the caller calls `prepare` with the `run_finished` event it is about to emit:
   the journal and that event are loaded and retention applied, uncommitted.
4. On success, the caller appends `run_finished`, commits, closes the journal and calls
   `clean`. On failure, it keeps the journal, appends the row of `load_incident` and reports
   `MG-1101` (MG-REQ-0277).

5. As a `run` or `backfill` ends, before `run_finished`, the caller appends its entry to the
   audit log with `append_audit`. It waits on the `Clock` until the lock of the log is free, then
   reads the log, the canonical JSON of the
   entry with the next `sequence` and `previous` is added, and the whole log is written to a
   temporary file renamed onto it. The audit log is never loaded into the ops tables and
   never expired.

6. `mergus lineage` reads, for each model, the `ops.lineage` rows of the newest run of the
   environment that recorded its lineage and did not start after the run of the current
   manifest, walks them from the root, and gives each raw table the newest succeeded
   `ops.loads` row that finished before the run that reads it started. Without `ops.duckdb`,
   nothing is created and the root has no edge.

Rows are inserted with bound parameters, each cast to its column type; identifiers are
quoted with `quote_identifier` (MG-REQ-0007).

## Dependencies

- `mergus-ports`: the `Database`, `FileSystem` and `Clock` ports.
- `mergus-contracts`: the `mergus_run_report` type, its validation and canonical JSON, and the
  canonical JSON of each audit line (MG-REQ-0208).
- `mergus-security`: the `Witness` the journal checks each line with (MG-REQ-0145), and the
  hash chain of the audit log (`next_link`).
- `arrow`: the run ids retention reads back.
- `serde_json`, `thiserror`.
