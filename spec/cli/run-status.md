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
0 whenever it printed a status; the run's own exit code is in its report:

1. MG-REQ-1316.1: `run status` is a command of its own in `mergus_cli` (MG-REQ-1348), with
   the summary "Show how a run goes, or wait for its end.", `json` true, `dry_run` false and
   the exit codes 0, 1 and 10. After `run`, the word `status` followed by one argument of the
   form of a `run_id` (MG-REQ-0296.1) is this command; anything else after `run` is a
   selection (MG-REQ-1305), so `mergus run status` alone runs a model named `status`.
2. MG-REQ-1316.2: it reads the ops directory of the project (MG-REQ-0278.1), whatever the
   environment of the run. The run is found in this order: its report
   `reports/<run_id>.json` (MG-REQ-1106.1) means it ended; else its journal
   `journal/<run_id>.jsonl` means it is `running` while its journal lock is held
   (MG-REQ-1102.6), and `crashed` when not and its report is still missing when looked for
   again after that test; else its `ops.runs` row gives its status. A run
   found in none of them stops the command with `MG-1316`, exit code 1.
3. MG-REQ-1316.3: the status is `running`, `crashed`, or the `status` of the run's
   `run_finished` event (`succeeded` or `failed`; a cancelled run is `failed` with exit code
   7).
4. MG-REQ-1316.4: with `--json` it prints one `mergus_run_status` 1.0.0 document
   (`schemas/mergus_run_status/v1/`) alone, as MG-REQ-0261.1 says: `contract`,
   `contract_version`, `run_id`, `command`, `environment`, `status`, `current_steps`,
   `report` and `timed_out`. `current_steps` lists each `step_started` of the journal with
   no `step_finished` yet, as `step_id`, `model` and `started_at`, by `started_at` then
   `step_id`; it is empty when no step runs or the run is not `running`. `report` is the run
   report object once it exists, else null. `timed_out` is true only when `--wait` reached
   its timeout. Without `--json` it prints the run id, the status and either the current
   steps or the exit code, one per line.
5. MG-REQ-1316.5: `--wait` returns within one second after the run's report exists or its
   journal lock is released, and prints the status found then. `--timeout <duration>` takes
   the form of `--max-wall-time` (MG-REQ-0718.1) and defaults to `10m`; at the timeout the
   command prints the status at that moment, with `timed_out` true, and exits 0.
   `--timeout` without `--wait`, or a duration of another form, is an invalid command line,
   `MG-1301`, exit code 1.
6. MG-REQ-1316.6: `run status` writes no journal and changes nothing (MG-REQ-1102.1).

- Kind: behavior
- Verify: test `mg_req_1316_run_status_waits_until_end_or_timeout`
- Phase: 0.8
- Decision: 0014, 0102, 0133
