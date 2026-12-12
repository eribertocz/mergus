# mergus-ops

Journal, ops tables, logs, OpenTelemetry, OpenLineage.

## What it does

- Finds the ops directory of a project: the `location` of `[ops]` for the profiles `local`
  and `shared`, `.mergus/ops/` under the project root otherwise (MG-REQ-0278.1), and reads
  `detail_days` and `summary_months` of `[ops]` (MG-REQ-1104.1).
- Writes the journal of a run, `journal/<run_id>.jsonl`: one line
  `{"kind": <kind>, "data": <object>}` per event or ops row, flushed before the caller acts on
  it, and refused when it holds a secret value the process read (MG-REQ-1102, MG-REQ-0145).
- Creates `ops.duckdb`, the schema `ops`, its eleven tables and the row of `ops.contract`
  (`mergus_ops`, `1.0.0`) when they are missing (MG-REQ-0275, MG-REQ-0278).
- Loads a journal into the ops tables in one transaction, deriving the `ops.runs` row from
  the `run_started` and `run_finished` events (`crashed` without `run_finished`), replacing
  the rows of a run loaded before (MG-REQ-1102.3, MG-REQ-1102.4).
- Loads the journals other runs left, oldest first, and deletes each one loaded.
- Applies two-tier retention: summarizes each day older than `detail_days` into
  `ops.daily_summary`, deletes its detail except open incidents and unresolved alerts, and
  deletes summary rows older than `summary_months` (MG-REQ-1104).
- Builds the run report from the journal and the plan, and writes `reports/<run_id>.json`,
  the canonical JSON of a `mergus_run_report` 1.0.0 document; retention deletes it with the
  run's log file (MG-REQ-1106).
- Builds the `ops.incidents` row `MG-1101` of a journal that could not be loaded
  (MG-REQ-0277.2).
- Appends one entry per `run` or `backfill` to the audit log, `audit.jsonl` in the ops
  directory: the canonical JSON of the entry with `sequence` and `previous`, the SHA-256 of
  the line before (MG-REQ-1054, MG-REQ-1055). It is never loaded into the ops tables and
  never expired.
- Writes log lines of metadata only: names, counts, durations and codes, typed so that no
  free text or row value can be passed (MG-REQ-1103).

## What it does not

- It does not decide when a run starts or ends: the CLI and the runtime call it.
- It does not emit events or diagnostics; the caller reports the warning `MG-1101`.
- It has no remote ops store, no OpenTelemetry export and no OpenLineage events yet.
- The load registry of raw (MG-REQ-0514) still lives in the ops zone of the runtime.
