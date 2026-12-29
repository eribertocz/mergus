---
id: run-scheduler
title: The schedule process, retries, brake, time limits and why
crate: mergus-schedule
phase: "0.8"
status: draft
depends_on: [run-scheduling, cli-commands]
---

# The scheduler

`mergus schedule` is the one process that starts runs by itself. A project that uses cron or
another orchestrator instead never starts it, and nothing else changes (MG-REQ-0741).

| Command | Does |
|---|---|
| `mergus schedule [--env <env>]` | Runs the schedule of one environment until it is stopped |
| `mergus schedule status [--env <env>]` | Prints what the schedule will do next and why |
| `mergus schedule pause [--env <env>]` | Stops starting runs until `resume` |
| `mergus schedule resume [--env <env>]` | Starts again after a pause or the emergency brake |
| `mergus why <model> [--env <env>]` | Explains the last decision about one model |

### MG-REQ-0748 · The schedule process

`mergus schedule` MUST evaluate freshness and triggers once a minute and start at most one run
at a time, for one environment.

1. MG-REQ-0748.1: `--env` defaults to `prod`. `schedule` and its subcommands accept `prod`
   and `staging` only (MG-REQ-1227): an environment that is not declared stops them with
   `MG-1201`, and a declared one other than these two with `MG-0716`, both exit code 1.
2. MG-REQ-0748.2: one scheduler runs per environment and ops directory: it holds an
   operating-system lock on `schedule/<environment>.lock` in the ops directory
   (MG-REQ-0278.1), a file in which it writes its host and `pid`. A second one stops with
   `MG-0717`, exit code 1, naming them. Two machines with separate ops directories are not
   prevented from scheduling one environment; the lease (MG-REQ-0734) still keeps one
   publisher.
3. MG-REQ-0748.3: a tick happens at second 0 of every minute of the `Clock` port, also while
   a run is in progress. A tick evaluates, in this order: the pause (MG-REQ-0737), breaches
   (MG-REQ-0732.1), every `cron` time after the previous tick up to this one, taken as one
   firing (MG-REQ-0738), `source` triggers whose `every` has passed, due gold tables
   (MG-REQ-0731.2), then the retry planned, whose time is reached at the first tick at or
   after it, or the pending run (MG-REQ-0735.2).
4. MG-REQ-0748.4: a run it starts is the child process `mergus run --env <environment>
   --json --retries-left <n>`, with the scheduler's `--lang` when given, followed by its
   selection when it has one, with the scheduler's own executable, in a process group of its
   own (on Windows, a new console process group). Before starting it, the scheduler records
   the child's `pid` and start time in its state, and adds the `run_id` of the child's
   `run_started` event. It starts no run while its child has not ended.
5. MG-REQ-0748.5: it prints one line per decision (a run started with its reasons, a run ended
   with its exit code, a retry planned, a pause). With `--json` it prints instead, one after
   the other, the complete event stream of each run it starts (MG-REQ-0260), and no event of
   its own: its own exit code is not a run's (MG-REQ-0262). An error before its first run
   (MG-REQ-0748.1, .2) prints `run_started`, the error's `diagnostic` and `run_finished`, as
   any command that fails (MG-REQ-0297).
6. MG-REQ-0748.6: on SIGINT, or the console's Ctrl-C event, it starts no new run, waits for
   its child and exits with 0; on a second one it sends the child's process group SIGINT,
   which cancels it (MG-REQ-0708), and exits with 7. On a termination signal (SIGTERM) it
   sends the child's process group SIGINT at once and exits with 7, so a supervisor's grace
   period is enough. On Windows, sending a console event to one process group needs code
   Mergus does not have (no `unsafe`, MG-REQ-0170): the console's close event reaches the
   child as well, which cancels itself (MG-REQ-0708); on a second Ctrl-C the scheduler ends
   the child through the `Process` port's termination and exits with 7, and the next run of
   the environment recovers the child's journal as `crashed` (MG-REQ-1102.4).
7. MG-REQ-0748.7: the breach checks and the alerts of a tick, the brake and `resume` write
   their `ops.incidents` and `ops.alerts` rows directly (MG-REQ-1102.1), opening the ops
   database only for one transaction, in which an incident is opened only when no open one
   has the same key (MG-REQ-1125.2). Their `run_id` is the current manifest's for a breach,
   and the last scheduled run's for the brake and its resolution, with the fallback of
   MG-REQ-0737.2. A busy ops database is
   tried again at the next tick.

- Kind: behavior
- Verify: test `mg_req_0748_schedule_ticks_and_starts_one_run`
- Decision: 0131

### MG-REQ-0749 · The schedule state

The scheduler MUST keep its state in `schedule/<environment>.json` in the ops directory, so
that a restart continues where it stopped.

1. MG-REQ-0749.1: it holds: `paused` and its reason; the count of consecutive failed runs;
   the time of the last tick; the run in progress (MG-REQ-0748.4); per trigger, when it last
   fired and was last checked, and for a files source the path, size and modification time of
   each file of its last firing listing; the pending run with its reasons and selections; the
   retry planned with its time and the retries left; per gold table with `fresh` or reached by a
   trigger, the last decision of MG-REQ-0740.1.
2. MG-REQ-0749.2: every writer (the scheduler at the end of each tick, `pause`, `resume`)
   reads, changes and renames the file while holding an operating-system lock on
   `schedule/<environment>.state.lock`, so no change is lost.
3. MG-REQ-0749.3: at start, a run in progress recorded in the state with no `run_id`, or whose
   run is not alive (MG-REQ-0503.3), counts as one failed run (MG-REQ-0737.1), so a crash loop
   trips the brake. One still alive is a run in progress (MG-REQ-0735.1); its result is not
   counted.
4. MG-REQ-0749.4: the file is internal: its layout is not a contract; `schedule status` and
   `why` are its public views. An unreadable file is renamed with the suffix `.broken` and
   the scheduler starts from an empty state, with a warning.

- Kind: behavior
- Verify: test `mg_req_0749_schedule_state_survives_restart`
- Decision: 0131

### MG-REQ-0750 · schedule status, pause and resume

`schedule status` MUST show what the schedule will do next; `pause` and `resume` MUST change it
with or without a scheduler running.

1. MG-REQ-0750.1: `schedule status` prints whether a scheduler is running, the pause and its
   reason, the live lease, the run in progress, the pending run, the retry planned, each
   trigger with its next time or next check, and each gold table with `fresh` with its age
   and the time it becomes due. With `--json` it prints one `mergus_schedule` 1.0.0 document
   (`schemas/mergus_schedule/v1/`) alone (MG-REQ-0261.1): `contract`, `contract_version`,
   `environment`, `scheduler_running` (boolean), `paused` (boolean), `paused_reason`,
   `failed_runs` (integer), `lease` ({`run_id`, `command`, `host`, `expires_at`}),
   `run_in_progress` (`run_id`), `pending` ({`since`, `reasons`}), `retry` ({`at`,
   `retries_left`}), `triggers` (array of {`name`, `kind` `cron` or `source`, `next_at`,
   `last_fired_at`}, by `name`) and `tables` (array of {`model`, `fresh`, `age_seconds`,
   `due_at`}, by `model`). A member with no value is absent (MG-REQ-0253.6); times are
   RFC 3339 UTC (MG-REQ-0296.3).
2. MG-REQ-0750.2: `schedule pause` and `schedule resume` write `paused` in the state
   (MG-REQ-0749.2); a running scheduler reads it at its next tick. They accept
   `--idempotency-key` (MG-REQ-1313). `resume` also sets the count of failed runs to 0 and
   resolves the `emergency_brake` incident (MG-REQ-1125.3).

- Kind: behavior
- Verify: test `mg_req_0750_schedule_status_pause_resume`
- Decision: 0131

### MG-REQ-0736 · Retries only for transient errors

Transient errors MUST be retried with exponential backoff and jitter; permanent errors MUST
NOT be retried and MUST alert at once with the fix.

1. MG-REQ-0736.1: a scheduled run that ends with exit code 3 or 4 is started again, at most 3
   times, after 1, 2 and 4 minutes, each multiplied by a factor from 0.8 to 1.2 drawn from the
   `Random` port, at the first tick at or after that time.
2. MG-REQ-0736.2: `mergus run` and `mergus backfill` take `--retries-left <n>`, an integer
   from 0 (any other value is MG-REQ-0297), telling the run how many retries follow it: with
   `n` above 0, an exit code 3 opens no `run_failed` incident (MG-REQ-1124.2). It is not part
   of the argument hash of MG-REQ-1313. The scheduler passes 3, 2, 1 and 0; an external
   orchestrator that retries may pass the same.
3. MG-REQ-0736.3: a run that ends with another code is not started again. Its alert
   (MG-REQ-1124.2) is sent at its end, and its `code` names the error whose catalog file
   holds the fix (MG-REQ-1331).
4. MG-REQ-0736.4: a run and its retries count as one run, with the exit code of the last one.

5. MG-REQ-0736.5: from phase 0.10 a table that fails to load is tried again inside the run, at those times (MG-REQ-0753.2), and a run is started again only for an error of its other half, which loads nothing again.

- Kind: behavior
- Verify: test `mg_req_0736_only_transient_errors_retried`
- Decision: 0131, 0201

### MG-REQ-0737 · Emergency brake

After N consecutive failed runs (default 3), `mergus schedule` MUST pause the environment's
schedule, raise an incident with the reason, and resume only with `mergus schedule resume`.

1. MG-REQ-0737.1: N is `[schedule] pause_after`. A scheduled run failed when its exit code
   (MG-REQ-0736.4) is neither 0 nor 7; a run that ends with 0 sets the count to 0.
2. MG-REQ-0737.2: a paused schedule starts no run and keeps checking breaches
   (MG-REQ-0732.1); what fires meanwhile joins the pending run (MG-REQ-0735.1). The brake
   opens the `emergency_brake` incident with `MG-1108` (MG-REQ-1125.1); its `run_id` is the
   last run's, or, when the state has seen no `run_id` of a run of the environment (every
   counted run died before its `run_started`, MG-REQ-0749.3), the `run_id` of the scheduler's
   own invocation (MG-REQ-0748.5).
3. MG-REQ-0737.3: a pause by `schedule pause` opens no incident.

4. MG-REQ-0737.4: from phase 0.10 only the runs whose models failed count, and the brake pauses only the computing of models (MG-REQ-0756.4). `schedule pause` pauses both halves.

- Kind: behavior
- Verify: test `mg_req_0737_schedule_pauses_after_failures`
- Decision: 0131, 0201

### MG-REQ-0738 · No catch-up storm

After the scheduler was down, it MUST run once and process everything pending, never once per
missed schedule.

1. MG-REQ-0738.1: every `cron` time between the last tick of the state and now is one firing
   (MG-REQ-0748.3), whatever their number and their triggers.
2. MG-REQ-0738.2: with no state, no past time fires.

- Kind: behavior
- Verify: test `mg_req_0738_single_run_after_downtime`
- Decision: 0131

### MG-REQ-0739 · Time limits

A maximum duration MUST be configurable per run and per model; exceeding it stops the run as
a run limit does.

1. MG-REQ-0739.1: per run it is `[limits] wall_time` (MG-REQ-0718).
2. MG-REQ-0739.2: per model it is the model option `wall_time`, a duration in the form of
   MG-REQ-0718.1 or, from phase 0.9, of MG-REQ-0384.1, measured from the start of the model's
   step and checked between its
   batches. Exceeding it stops the step and the run with `MG-0715`, exit code 1, naming the
   model, the limit and the time reached; nothing is published (MG-REQ-0718.3).

- Kind: behavior
- Verify: test `mg_req_0739_time_limit_stops_run`
- Decision: 0131

### MG-REQ-0740 · why

`mergus why <model>` MUST explain the last decision about the model (ran, skipped, waiting)
with the facts behind it: freshness, source data times, fingerprint changes.

1. MG-REQ-0740.1: the decision is the newest of the schedule state's and of the model's step in
   the `plan_ready` event of the newest run's journal (MG-REQ-0710.2), which holds every
   step's action, `skip` included. It is one of: `ran`, with the `run_id`, its reasons (trigger
   names, `fresh`, or `manual` for a run the state did not start) and its changed inputs, compared
   with the newest earlier run that computed the model: a model input whose `ops.steps`
   `step_id` (its fingerprint, MG-REQ-0743) differs from the one it had in that run, and a raw
   input with a committed `ops.loads` row of more than 0 `rows` that finished after that run
   started and before this one started; with no earlier such run, every input; `skipped`, with the run that skipped it;
   `failed`, with the run and its error code; `waiting`, with the time it becomes due or the
   next time of its triggers, and what holds it: nothing, the pause, a live lease, a run in
   progress or a retry planned.
2. MG-REQ-0740.2: it also prints `fresh`, the age (MG-REQ-0731.1), `data_as_of`, and per raw
   table the `started_at` of the `ops.loads` row of MG-REQ-0731.1 and the last
   `watermark_after` of the load registry (MG-REQ-0514). It reads the current manifest,
   the journals and plans, `ops.runs`, the load registry (MG-REQ-0514) and the schedule
   state, and works with no
   scheduler running. An environment that never published is a manifest with no table here,
   not MG-REQ-1229.
3. MG-REQ-0740.3: with `--json` it prints one `mergus_why` 1.0.0 document
   (`schemas/mergus_why/v1/`) alone (MG-REQ-0261.1): `contract`, `contract_version`,
   `environment`, `model`, `decision`, `run_id`, `reasons` (strings), `changed_inputs`
   (strings), `error_code`, `held_by` (`pause`, `lease`, `run`, `retry`), `due_at`, `fresh`,
   `age_seconds`, `data_as_of` and `sources` (array of {`source`, `table`, `loaded_at`,
   `watermark_after`}, by `source` then `table`). A member with no value is absent. An
   unknown model is the error of `explain` for an unknown model, naming the closest one
   (MG-REQ-1352.3).

- Kind: behavior
- Verify: test `mg_req_0740_why_explains_decision`
- Decision: 0131

### MG-REQ-0741 · External orchestrators

`mergus run` MUST behave identically under cron or any external orchestrator, relying only on
its exit code and `--json` events.

1. MG-REQ-0741.1: the lease (MG-REQ-0734), the limits (MG-REQ-0739), `--retries-left`
   (MG-REQ-0736.2), the alerts and the breach check at the end of a run (MG-REQ-0732.1) are
   the run's own and need no scheduler. Retries, the brake and coalescing are the
   scheduler's, or the orchestrator's.

- Kind: behavior
- Verify: test `mg_req_0741_run_is_orchestrator_agnostic`
- Decision: 0131
