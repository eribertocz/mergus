---
id: observability-journal
title: run_id, journal first, retention and cost
crate: mergus-ops
phase: "0.7"
status: draft
depends_on: [contracts-ops-tables]
---

# Journal

### MG-REQ-1101 · run_id ties everything

Every run MUST have a `run_id` that is also its OpenTelemetry trace id, carried by every log
line, metric, lineage event, report, manifest and alert of the run:

1. MG-REQ-1101.1: the `run_id` is the one of MG-REQ-0296.1;
2. MG-REQ-1101.2: in phase 0.7 the carriers are the events, the journal lines, the log lines
   (MG-REQ-1103), every ops row of the run, the manifest it writes and the run report
   (MG-REQ-1106); metrics, lineage events and alerts carry it from the issue or phase that
   adds them.

- Kind: behavior
- Verify: test `mg_req_1101_run_id_everywhere`
- Decision: 0091

### MG-REQ-1102 · Journal first

Every event MUST be appended immediately to a local append-only journal (JSON Lines, one
file per run) before anything else is done with it. The finalizer loads the journal into
the ops tables. A journal left by a crashed run MUST be loaded at the start of the next run:

1. MG-REQ-1102.1: the journal of a run is `journal/<run_id>.jsonl` in the ops directory of
   MG-REQ-0278.1. Only the commands that change data or state write one, with or without
   `--json`: `run` and `backfill`, and `promote`, `rollback`, `forget`, `restore` and
   `restore-table` once their issues add them. Every other command, such as `validate`,
   `plan`, `ls`, `explain`, `doctor`, `new model`, `add source` or `secret`, writes no
   journal, no log line and no ops database, and creates no ops directory.
2. MG-REQ-1102.2: each line is one JSON object `{"kind": <kind>, "data": <object>}`. Kind
   `event` holds the `mergus_events` document exactly as emitted. Kinds `step`, `quality`,
   `profile`, `failing_row`, `load` and `incident` hold one row of the ops table of the same
   name (`failing_row` for `ops.failing_rows`), its members named as the columns. A line is
   written and flushed before the event is printed or acted on.
3. MG-REQ-1102.3: the finalizer (MG-REQ-0709) loads the journal into the ops tables in one
   transaction, deriving the `ops.runs` row from the `run_started` and `run_finished` events,
   then deletes the file. A journal that fails to load is kept (MG-REQ-0277.1).
4. MG-REQ-1102.4: at its start, every command that writes a journal loads, before anything
   else, every other file of `journal/`, oldest first by modification time, then deletes each
   one it loaded. A journal with no `run_finished` gives its run `status` `crashed` and a null
   `exit_code`. Loading a journal twice adds no row twice: rows of a `run_id` already in
   `ops.runs` are replaced.
5. MG-REQ-1102.5: when such a command cannot create its journal (the ops directory cannot be
   written), it emits one `diagnostic` warning `MG-1101` naming the directory, goes on without
   a journal, and its exit code and publication are unchanged; its rows are not recorded.

- Kind: behavior
- Verify: test `mg_req_1102_journal_survives_crash`
- Decision: 0091

### MG-REQ-1103 · Logs carry metadata only

The internal logging API MUST accept only metadata (names, counts, durations, codes), never
row values. The only exception is the failing-row sample of MG-REQ-0815:

1. MG-REQ-1103.1: a log line is one JSON object in `logs/<run_id>.jsonl` in the ops directory,
   with `run_id`, `timestamp` (MG-REQ-0296.3), `level` (`error`, `warning`, `info` or
   `debug`), `event` (a name) and `fields`, an object whose values are names, counts
   (integers from 0), durations (integer milliseconds) or codes (`MG-####`);
2. MG-REQ-1103.2: a name is 1 to 200 characters of ASCII letters, digits and `_ . : / -`. The
   API takes typed values only, and returns an error and writes nothing when a name or a code
   does not match its form; it has no way to take free text or a value read from a row;
3. MG-REQ-1103.3: log files follow the detail retention of MG-REQ-1104.

- Kind: behavior
- Verify: test `mg_req_1103_log_api_rejects_row_values`
- Decision: 0091

### MG-REQ-1104 · Two-tier retention

Ops detail MUST be kept 30 days and a daily summary (durations, rows, success rate, quality
per table) 13 months by default, both configurable:

1. MG-REQ-1104.1: `project.toml` `[ops]` takes `detail_days` (integer 1 to 3650, default 30)
   and `summary_months` (integer 1 to 120, default 13); another value is a configuration
   error of MG-REQ-0316;
2. MG-REQ-1104.2: after loading journals, the finalizer takes the cutoff `now - detail_days`
   days. For each UTC day before the cutoff that has runs and no `ops.daily_summary` row, it
   writes one row per model with steps that day and one row `*`: `runs`, `succeeded`
   (succeeded steps, or runs with exit code 0 for `*`), the sum of `duration_ms`, the sum of
   `rows`, and the counts of `quality` rows passed, warned and failed. It then deletes, from
   every other ops table, the rows of runs started before the cutoff, except `open`
   incidents and alerts not resolved, and the log files of those runs;
3. MG-REQ-1104.3: it deletes the `ops.daily_summary` rows whose `day` is more than
   `summary_months` calendar months before today;
4. MG-REQ-1104.4: days are UTC days of `started_at`, and now is the `Clock` port.

- Kind: behavior
- Verify: test `mg_req_1104_ops_retention_tiers`
- Decision: 0091

### MG-REQ-1105 · Observability costs under two percent

Journal, ops tables, profiles and telemetry together MUST add less than 2% to the duration
of the reference benchmark run.

- Kind: process
- Verify: check `benchmarks`

### MG-REQ-1106 · Run report

Every run MUST produce a report with `run_id`, `plan_id`, start and end, per model (skipped,
full, which periods, rows, duration), boundaries, gates passed, test results, the published
manifest or the reason for not publishing, and the failing-row samples.

- Kind: behavior
- Verify: test `mg_req_1106_run_report_contents`

### MG-REQ-1107 · Actor in the journal and the audit chain

The journal and the hash-chained audit entries (MG-REQ-1054) MUST record the `actor` of
MG-REQ-0264 when one is set, with its `id`, `kind` and `on_behalf_of`, under the same trust rule.

- Kind: behavior
- Verify: test `mg_req_1107_audit_records_trusted_actor`
- Depends: MG-REQ-0264, MG-REQ-1054
- Decision: 0008, 0015

### MG-REQ-1108 · Every run names who started it

Every run and every action that changes something MUST record who started it, as the
`actor` of MG-REQ-0264, in its journal entries, its run report (MG-REQ-1106) and its audit
entries. Mergus takes the actor only from these places, never from a project file, an
argument or an environment variable:

1. MG-REQ-1108.1: the CLI: kind `person`, `id` the account the operating system reports for
   the process, read from the system, not from the environment;
2. MG-REQ-1108.2: a trigger (MG-REQ-0733): kind `service`, `id` `trigger:<name>`;
3. MG-REQ-1108.3: the UI (MG-REQ-1409) and the MCP adapter (MG-REQ-0290), as their rules say.

A run with no actor is not possible: the CLI always has one.

- Kind: behavior
- Verify: test `mg_req_1108_run_records_who_started_it`
- Depends: MG-REQ-0264, MG-REQ-1107
- Decision: 0081

