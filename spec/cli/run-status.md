---
id: cli-run-status
title: run status
crate: mergus-cli
phase: "0.8"
status: draft
depends_on: [cli-commands, contracts-events, observability-journal]
---

# run status

An agent that started a run learns how it goes, or waits for its end, with one command.

### MG-REQ-1316 · run status

`mergus run status <run_id> --json` MUST print the run's status and its current steps, and
its run report once it ended. With `--wait` it MUST return as soon as the run ends, or at the
timeout with the status at that moment, so an agent waits without polling. The command exits
0 whenever it printed a status; the run's own exit code is in its document:

1. MG-REQ-1316.1: `run status` is a command of its own in `mergus_cli` (MG-REQ-1348), with
   the summary "Show how a run goes, or wait for its end.", `json` true, `dry_run` false and
   the exit codes 0, 1, 3, 7 and 10. Its arguments are the positional `run_id`, the flag
   `--wait`, the option `--timeout` (default `10m`) and the common ones, `--env` included.
   After `run`, when the first positional argument is
   `status` and exactly one other positional argument follows, options anywhere, the command
   is `run status`; any other positional arguments after `run` are a selection (MG-REQ-1305),
   so `mergus run status` alone and `mergus run sales status` select a model named `status`.
   A second argument not of the form of a `run_id` (MG-REQ-0296.1) stops with `MG-1316`.
2. MG-REQ-1316.2: it reads the project's ops directory (MG-REQ-0278.1) and creates nothing
   in it. `--env` is validated as MG-REQ-1206.3 says and does not filter: a `run_id` names
   one run of the project. The run is `running` while its journal lock (MG-REQ-1102.6) is
   held, tested without creating the lock file. Once the lock is free, the run has ended:
   its report `reports/<run_id>.json` (MG-REQ-1106.1) gives its status; with no report, its
   journal `journal/<run_id>.jsonl` gives it, from its `run_finished` or else `crashed`;
   with neither, its `ops.runs` row gives it. A run found in none of them, or whose journal
   was never written (MG-REQ-1102.5), stops the command with `MG-1316` ("Unknown run"),
   exit code 1. Outside a project the command stops as any other does.
3. MG-REQ-1316.3: `ops.duckdb` is opened read-only and never created. When another process holds
   it, the command tries again each second until the timeout of .6, or tries once more after one
   second when `--wait` is absent, then stops with `MG-1319` ("The ops database is busy"), exit
   code 3. From phase 0.10 it reads operations, which several programs open at once, and this wait ends (MG-REQ-0536.5).
4. MG-REQ-1316.4: the status is `running`, `crashed`, or the `status` of the run's
   `run_finished` event (`succeeded` or `failed`; a cancelled run is `failed` with exit code
   7). While another command recovers a crashed journal (MG-REQ-1102.4) it holds that lock,
   so the run reads `running` until the recovery ends.
5. MG-REQ-1316.5: with `--json` it prints one `mergus_run_status` 1.0.0 document
   (`schemas/mergus_run_status/v1/`) alone, as MG-REQ-0261.1 says. It always has
   `contract`, `contract_version`, `run_id`, `status`, `current_steps` and `timed_out`. As
   the schema subset has no null (`schemas/README.md`), these members are absent when they
   have no value: `command` and `environment` when the journal has no complete
   `run_started`, `exit_code` while `running` or when `crashed`, and `report` when the run
   has no report. `current_steps` lists each `step_started` of the journal with no
   `step_finished` yet, as `step_id`, `model` and `started_at`, by `started_at` then
   `step_id`; an incomplete last line of the journal is ignored. It is empty unless the run
   is `running`. `report` is the run report object, typed by `$defs/run_report`, a copy of
   the root of `schemas/mergus_run_report/v1/schema.json` without `$schema`, `$id` and
   `$defs`, whose own `$defs` are merged into the root's; a test fails when the copy
   differs. `timed_out` is true only when `--wait` reached its timeout. The examples are at
   least a valid `running` document, a valid ended one with its report, and an invalid one
   with an unknown member. Without `--json` it prints the lines `Run: <run_id>`, `Status:
   <status>`, then `Step: <model> (<step_id>)` for each current step, or `Exit code: <n>`
   once it has one, then `Timed out` when `timed_out` is true.
6. MG-REQ-1316.6: `--wait` returns within one second, measured by the `Clock` port, after
   the run's journal lock is free. `--timeout <duration>` takes the form of
   `--max-wall-time` (MG-REQ-0718.1) and defaults to `10m`; at the timeout the command prints
   the status at that moment, with `timed_out` true, and exits 0. `--timeout` without
   `--wait`, or a duration of another form, is an invalid command line, `MG-1301`, exit
   code 1. Ctrl-C while waiting ends the command with exit code 7.
7. MG-REQ-1316.7: `run status` writes no journal and changes nothing (MG-REQ-1102.1).

- Kind: behavior
- Verify: test `mg_req_1316_run_status_waits_until_end_or_timeout`
- Phase: 0.8
- Decision: 0014, 0102, 0133
