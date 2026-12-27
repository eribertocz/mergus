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
  (`mergus_ops`, `1.1.0`) when they are missing (MG-REQ-0275, MG-REQ-0278).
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
- Checks the alerts of an environment at the end of a run: opens one incident per root
  cause in `ops.incidents` and `ops.alerts` (`run_failed`, `quality_blocked`,
  `volume_anomaly`, `abnormal_duration`, and those the scheduler finds), resolves them when a
  later run passes, and posts each event to the webhook of `[alerts]` as a signed
  `mergus_alert` document, with retries and the warning `MG-1104` (MG-REQ-1124, MG-REQ-1125).
- Appends one entry per `run` or `backfill` to the audit log, `audit.jsonl` in the ops
  directory: the canonical JSON of the entry with `sequence` and `previous`, the SHA-256 of
  the line before (MG-REQ-1054, MG-REQ-1055). It is never loaded into the ops tables and
  never expired.
- Writes log lines of metadata only: names, counts, durations and codes, typed so that no
  free text or row value can be passed (MG-REQ-1103). `log_line` builds one without a file, and
  `Log::take_written` gives the lines written, for standard error with `--json`
  (MG-REQ-1128).
- Follows the runs of a project from another process, for `mergus ui` (MG-REQ-1432): the events of
  their journals as they are written, and the state of each incident.

## What it does not

- It does not decide when a run starts or ends: the CLI and the runtime call it.
- It does not emit events or diagnostics; the caller reports the warnings `MG-1101` and
  `MG-1104`, and resolves the secrets of `[alerts]`.
- It does not decide freshness breaches or the emergency brake: the scheduler finds them.
- It has no remote ops store, no OpenTelemetry export and no OpenLineage events yet.
- The load registry of raw (MG-REQ-0514) still lives in the ops zone of the runtime.
