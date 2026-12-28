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
   `restore-table` once their issues add them. `schedule`, `schedule pause` and
   `schedule resume` write no journal, but write their `ops.incidents` and `ops.alerts` rows
   directly (MG-REQ-0748.7), creating the ops database when it is missing. Every other
   command, such as `validate`,
   `plan`, `ls`, `explain`, `doctor`, `new model`, `add source` or `secret`, writes no
   journal, no log line and no ops database, and creates no ops directory.
2. MG-REQ-1102.2: each line is one JSON object `{"kind": <kind>, "data": <object>}`. Kind
   `event` holds the `mergus_events` document as emitted, and from phase 0.10 with `message` and
   `hint` in English whatever the language of the output (MG-REQ-1320.2). Kinds `step`,
   `quality`, `profile`, `failing_row`, `load` and `incident` (only the `MG-1101` incident of
   MG-REQ-0277.2) hold one row of the ops table of the same name (`failing_row` for
   `ops.failing_rows`), its members named as the columns. A line is written and flushed before
   the event is printed or acted on.
3. MG-REQ-1102.3: the finalizer (MG-REQ-0709) loads the journal into the ops tables in one
   transaction, deriving the `ops.runs` row from the `run_started` and `run_finished` events,
   then deletes the file. A journal that fails to load is kept (MG-REQ-0277.1).
4. MG-REQ-1102.4: at its start, every command that writes a journal loads, before anything else,
   every other file of `journal/`, oldest first by modification time, then deletes each one it
   loaded. A journal with no `run_finished` gives its run `status` `crashed` and a null
   `exit_code`. Loading a journal twice adds no row twice: rows of a `run_id` already in
   `ops.runs` are replaced; among `ops.incidents` only `MG-1101` incidents are replaced, and
   the alerts of MG-REQ-1124.5, never loaded from journals, are never replaced. From phase
   0.8 it takes the lock (.6) of each journal before loading it, skips a journal whose lock
   is held, keeps the lock until the journal is deleted, and deletes lock files only as .6
   says.
5. MG-REQ-1102.5: when such a command cannot create its journal (the ops directory cannot be
   written), it emits one `diagnostic` warning `MG-1101` naming the directory, goes on without
   a journal, and its exit code and publication are unchanged; its rows are not recorded.
6. MG-REQ-1102.6: from phase 0.8, a command that writes a journal holds an exclusive lock on
   `journal/<run_id>.lock`, through the `FileSystem` port as MG-REQ-0248.2 says, from before it
   creates its journal until its finalizer ends. A lock that can be taken belongs to no live
   command, so two commands of one project, such as a scheduled run and a `promote`, never load
   each other's journal while it is written. The finalizer ends in this order, after the alert
   check of MG-REQ-1124.6: it loads the journal with its pending `run_finished` (.3), appends
   `run_finished` and commits; when the load fails, the warning `MG-1101` and its incident come
   before `run_finished` in the journal, which is kept (MG-REQ-0277.1). It then writes the
   report (MG-REQ-1106.1) and deletes the journal only when it was loaded and the report
   written. It removes the lease, the scratch directory and the run lock (MG-REQ-0734,
   MG-REQ-0709), prints `run_finished`, writes the idempotency result (MG-REQ-1313.2), and
   releases the journal lock last. Only its owner deletes a lock file, after releasing it;
   recovery (.4) deletes a free lock file only when it has no journal and is more than 24 hours
   old. A lock that cannot be created is handled as a journal that cannot be created (.5).

- Kind: behavior
- Verify: test `mg_req_1102_journal_survives_crash`
- Decision: 0091

### MG-REQ-1103 · Logs carry metadata only

The internal logging API MUST accept only metadata (names, counts, durations, codes), never
row values. The only exception is the failing-row sample of MG-REQ-0815:

1. MG-REQ-1103.1: a log line is one JSON object in `logs/<run_id>.jsonl` in the ops directory,
   with `run_id`, `timestamp` (MG-REQ-0296.3), `level` (`error`, `warn`, `info` or `debug`;
   before phase 0.9, `warning` for `warn`), `event` (a name), from phase 0.9 `message` (the
   same name as `event`, never free text), and `fields`, an object whose values are names,
   counts (integers from 0), durations (integer milliseconds) or codes (`MG-####`);
2. MG-REQ-1103.2: a name is 1 to 200 characters of ASCII letters, digits and `_ . : / -`. The
   API takes typed values only, and returns an error and writes nothing when a name or a code
   does not match its form; it has no way to take free text or a value read from a row;
3. MG-REQ-1103.3: log files follow the detail retention of MG-REQ-1104.

- Kind: behavior
- Verify: test `mg_req_1103_log_api_rejects_row_values`
- Decision: 0091

### MG-REQ-1128 · With --json, standard error holds only log lines

From phase 0.9, with `--json`, every line Mergus writes to standard error MUST be one log
line of MG-REQ-1103.1, which meets the logs of C6 DLV-7.4 (`timestamp`, `level`, `message`):

1. MG-REQ-1128.1: each log line a command writes to its log file is also written to standard
   error, when it is written to the file, as the same object on one line;
2. MG-REQ-1128.2: a warning or an error that another rule prints for a person on standard
   error (such as MG-REQ-0709.2, MG-REQ-0731.5 and MG-REQ-1124.6) is written instead as a log
   line with `level` `warn` or `error`, `event` and `message` `diagnostic`, and `fields`
   `{"code": "<MG-####>"}`, with the `run_id` of the command;
3. MG-REQ-1128.3: an internal error (exit codes 10–19) writes one log line with `level`
   `error` and `message` `internal_error` before the command ends, and no other text;
4. MG-REQ-1128.4: nothing else is written there: no usage or help text (MG-REQ-0297 puts
   its diagnostic on standard output), no prompt (MG-REQ-1007.2 asks only without `--json`),
   no text of a library, no result of a command (one that has neither an event nor a document
   of MG-REQ-0261.1 is not written), and never the standard error of a child process, except
   the runs of `mergus schedule` (MG-REQ-0748.4), which meet this rule themselves;
5. MG-REQ-1128.5: without `--json`, standard error is unchanged: it is for a person.

- Kind: behavior
- Verify: test `mg_req_1128_json_stderr_holds_only_log_lines`
- Phase: 0.9
- Depends: MG-REQ-1103, MG-REQ-0260, MG-REQ-0261
- Decision: 0138

### MG-REQ-1104 · Two-tier retention

Ops detail MUST be kept 30 days and a daily summary (durations, rows, success rate, quality
per table) 13 months by default, both configurable:

1. MG-REQ-1104.1: `project.toml` `[ops]`, from phase 0.10 `[operations]`, takes `detail_days` (integer 1 to 3650, default 30)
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

1. MG-REQ-1106.1: every command that writes a journal (MG-REQ-1102.1) writes, in its
   finalizer, the file `reports/<run_id>.json` in the ops directory, also when it fails before
   planning, written from phase 0.8 to a temporary file whose name begins with `.`, renamed
   onto it; readers of `reports/` ignore such names. It
   is the canonical JSON (MG-REQ-0208) of one object, the contract
   `mergus_run_report` 1.0.0 in `schemas/mergus_run_report/v1/`;
2. MG-REQ-1106.2: its members are `contract`, `contract_version`, `run_id`, `command`,
   `environment`, `actor` (MG-REQ-0264), `started_at`, `finished_at`, `status` and
   `exit_code` (as `run_finished`), optional `error_code` (the `MG-####` that ended a failed
   run: the code of its first `diagnostic` of severity `error`), optional `plan_id` (absent
   when no plan was made), `models`, `gates`, `tests`, `failing_row_samples`, and either
   `manifest_id` or `not_published` (the code of the cause: the error code; the warning code
   that stopped publication, such as `MG-1205`; `cancelled` for a run interrupted under
   MG-REQ-0708; `no_gold` when stage 6 is skipped under MG-REQ-0719.5; or
   `nothing_to_publish` when every step was skipped);
3. MG-REQ-1106.3: `models` has one object per plan step, in plan order: `model`, `action`
   (`skip`, `full` or `incremental`, as the plan decided), `periods` (the computed periods as
   the plan writes them, empty for `skip` and `full`), `rows` and `duration_ms` (absent for a
   step that did not run), and `boundaries` (the step's `boundaries` of MG-REQ-0747.1);
4. MG-REQ-1106.4: `gates` has one object per gate checked, `gate` and `status` (`passed` or
   `blocked`); `tests` one object per `quality_result` event, `model`, `test`, `status` and
   `failing_rows`; `failing_row_samples` one object per test with a sample (MG-REQ-0815),
   `model`, `test` and `rows` (the number of rows stored in `ops.failing_rows`), never a row
   value;
5. MG-REQ-1106.5: reports follow the detail retention of MG-REQ-1104, like log files.

- Kind: behavior
- Verify: test `mg_req_1106_run_report_contents`
- Decision: 0095, 0098

### MG-REQ-1107 · Actor in the journal and the audit chain

The journal and the hash-chained audit entries (MG-REQ-1054) MUST record the `actor` of
MG-REQ-0264 when one is set, with its `id`, `kind` and `on_behalf_of`, under the same trust rule:

1. MG-REQ-1107.1: in the journal, the actor is the `actor` member of every event of the run
   (MG-REQ-1102.2), set from the sources of MG-REQ-1108 only;
2. MG-REQ-1107.2: in the audit log, it is the `actor` member of each entry (MG-REQ-1055.1).

- Kind: behavior
- Verify: test `mg_req_1107_audit_records_trusted_actor`
- Depends: MG-REQ-0264, MG-REQ-1054
- Decision: 0008, 0015, 0095

### MG-REQ-1108 · Every run names who started it

Every run and every action that changes something MUST record who started it, as the
`actor` of MG-REQ-0264, in its journal entries, its run report (MG-REQ-1106) and its audit
entries. Mergus takes the actor only from these places, never from a project file, an
argument or an environment variable:

1. MG-REQ-1108.1: the CLI: kind `person`, `id` the account the operating system reports for
   the process, read from the system, not from the environment: on Unix the user name of the
   effective user id in the system's user database, or `uid:<number>` when it has none; on
   Windows `sid:<sid>`, the security identifier of the process token in its string form
   (`S-1-5-...`). It is read through the `Environment` port;
2. MG-REQ-1108.2: a trigger (MG-REQ-0733), from the phase that adds triggers: kind `service`,
   `id` `trigger:<name>`;
3. MG-REQ-1108.3: the UI (MG-REQ-1409) and the MCP adapter (MG-REQ-0290), as their rules say.

A run with no actor is not possible: the CLI always has one. In this phase the actions that
change something are the commands that write a journal (MG-REQ-1102.1).

- Kind: behavior
- Verify: test `mg_req_1108_run_records_who_started_it`
- Depends: MG-REQ-0264, MG-REQ-1107
- Decision: 0081, 0095, 0098

