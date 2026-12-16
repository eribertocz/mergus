---
id: run-scheduler
title: The schedule process, retries, brake, time limits and why
crate: mergus-runtime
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

1. MG-REQ-0748.1: `--env` defaults to `prod`. An environment named `dev` or starting with
   `dev-` stops the command with `MG-0716`, exit code 1 (MG-REQ-1227).
2. MG-REQ-0748.2: one scheduler runs per environment: it holds an operating-system lock on
   `schedule/<environment>.lock` in the ops directory (MG-REQ-0278.1) while it lives. A second
   one stops with `MG-0717`, exit code 1, naming the host and `pid` of the first.
3. MG-REQ-0748.3: a tick happens at second 0 of every minute of the `Clock` port. A tick
   evaluates, in this order: the pause (MG-REQ-0737), breaches (MG-REQ-0732.1), `cron`
   triggers, `source` triggers whose `every` has passed, due models (MG-REQ-0731.1), and the
   pending run (MG-REQ-0735).
4. MG-REQ-0748.4: a run it starts is `mergus run --env <environment>` with no other option,
   in the scheduler's own process, with its own `run_id`, journal and report
   (MG-REQ-1102.1). The scheduler starts no run while one it started has not ended.
5. MG-REQ-0748.5: it prints one line per decision (a run started and its reasons, a run ended
   and its exit code, a retry planned, a pause). It does not accept `--json`: every run it
   starts has its journal, and `schedule status --json` gives its state.
6. MG-REQ-0748.6: on the first interrupt or termination signal it starts no new run, waits
   for the run in progress and exits with 0. On a second one it cancels that run
   (MG-REQ-0262, exit code 7) and exits with 7.

- Kind: behavior
- Verify: test `mg_req_0748_schedule_ticks_and_starts_one_run`
- Decision: 0131

### MG-REQ-0749 · The schedule state

The scheduler MUST keep its state in `schedule/<environment>.json` in the ops directory,
written atomically at the end of every tick, so that a restart continues where it stopped.

1. MG-REQ-0749.1: it holds: `paused` and its reason; the count of consecutive failed runs;
   the time of the last tick; per trigger, when it last fired and was last checked, and for a
   files source the newest modification time seen with the paths at that time; the pending
   run and its reasons; the retry planned; and, per model with `fresh` or reached by a
   trigger, the last decision of MG-REQ-0740.1.
2. MG-REQ-0749.2: the file is internal: its layout is not a contract. `schedule status` and
   `why` are its public views.
3. MG-REQ-0749.3: an unreadable state file is renamed with the suffix `.broken` and the
   scheduler starts from an empty state, with a warning.

- Kind: behavior
- Verify: test `mg_req_0749_schedule_state_survives_restart`
- Decision: 0131

### MG-REQ-0750 · schedule status, pause and resume

1. MG-REQ-0750.1: `schedule status` prints whether a scheduler is running, whether it is
   paused and why, the live lease (MG-REQ-0734), the pending run, the retry planned, each
   trigger with its next time or next check, and each model with `fresh` with its age and the
   time it becomes due. With `--json` it prints one `mergus_schedule` 1.0.0 document
   (`schemas/mergus_schedule/v1/`) alone (MG-REQ-0261.1).
2. MG-REQ-0750.2: `schedule pause` and `schedule resume` write `paused` in the state, with or
   without a scheduler running, which reads it at its next tick. They accept
   `--idempotency-key` (MG-REQ-1313). `resume` also clears the count of failed runs and
   resolves the `emergency_brake` incident (MG-REQ-1125.3).

- Kind: behavior
- Verify: test `mg_req_0750_schedule_status_pause_resume`
- Decision: 0131

### MG-REQ-0736 · Retries only for transient errors

Transient errors MUST be retried with exponential backoff and jitter; permanent errors MUST
NOT be retried and MUST alert at once with the fix.

1. MG-REQ-0736.1: a scheduled run that ends with exit code 3 or 4 is started again, at most 3
   times, after 1, 2 and 4 minutes, each multiplied by a factor from 0.8 to 1.2 drawn from the
   `Random` port.
2. MG-REQ-0736.2: a run that ends with another code is not started again. Its `run_failed` or
   `quality_blocked` alert (MG-REQ-1124.2) is sent at its end; its `code` names the error
   whose catalog file holds the fix (MG-REQ-1331).
3. MG-REQ-0736.3: a run and its retries count as one run, with the exit code of the last one.

- Kind: behavior
- Verify: test `mg_req_0736_only_transient_errors_retried`
- Decision: 0131

### MG-REQ-0737 · Emergency brake

After N consecutive failed runs (default 3), `mergus schedule` MUST pause the project's
schedule, raise an incident with the reason, and resume only with `mergus schedule resume`.

1. MG-REQ-0737.1: N is `[schedule] pause_after`. A scheduled run failed when its exit code
   (MG-REQ-0736.3) is neither 0 nor 7; a run that ends with 0 sets the count to 0.
2. MG-REQ-0737.2: a paused schedule starts no run and keeps checking breaches
   (MG-REQ-0732.1). The pause opens the `emergency_brake` incident with `MG-1108`, whose
   `cause` names the last run and its error code.
3. MG-REQ-0737.3: a pause by `schedule pause` opens no incident.

- Kind: behavior
- Verify: test `mg_req_0737_schedule_pauses_after_failures`
- Decision: 0131

### MG-REQ-0738 · No catch-up storm

After the scheduler was down, it MUST run once and process everything pending, never once per
missed schedule.

1. MG-REQ-0738.1: at its first tick the scheduler takes every `cron` time between the last
   tick of the state and now as one firing, whatever their number and their triggers.
2. MG-REQ-0738.2: with no state, no past time fires.

- Kind: behavior
- Verify: test `mg_req_0738_single_run_after_downtime`
- Decision: 0131

### MG-REQ-0739 · Time limits

A maximum duration MUST be configurable per run and per model; exceeding it stops the run as
a run limit does.

1. MG-REQ-0739.1: per run it is `[limits] wall_time` (MG-REQ-0718).
2. MG-REQ-0739.2: per model it is the model option `wall_time`, a duration in the form of MG-REQ-0384.1 from this phase on,
   measured from the start of the model's step and checked between its batches. Exceeding it
   stops the step and the run with `MG-0715`, exit code 1, naming the model, the limit and
   the time reached; nothing is published (MG-REQ-0718.3).

- Kind: behavior
- Verify: test `mg_req_0739_time_limit_cancels`
- Decision: 0131

### MG-REQ-0740 · why

`mergus why <model>` MUST explain the last decision about the model (ran, skipped, waiting)
with the facts behind it: freshness, source data times, fingerprint changes.

1. MG-REQ-0740.1: the decision is one of: `ran`, with the `run_id`, its reasons (a trigger
   name, `fresh`, or `manual`) and what changed in its fingerprint (MG-REQ-0711); `skipped`,
   with the run that skipped it and its unchanged inputs; `failed`, with the run and its error
   code; `waiting`, with the time it becomes due or the next time of its triggers, and what
   holds it: nothing, the pause, a live lease or a retry planned.
2. MG-REQ-0740.2: it also prints `fresh`, `data_as_of`, the age, and per source the time and
   `watermark_after` of its last load. It reads the current manifest, `ops.runs`,
   `ops.steps`, `ops.loads` and the schedule state, and works with no scheduler running.
3. MG-REQ-0740.3: with `--json` it prints one `mergus_why` 1.0.0 document
   (`schemas/mergus_why/v1/`) alone (MG-REQ-0261.1). An unknown model is the error of an
   unknown model name of `explain`.

- Kind: behavior
- Verify: test `mg_req_0740_why_explains_decision`
- Decision: 0131

### MG-REQ-0741 · External orchestrators

`mergus run` MUST behave identically under cron or any external orchestrator, relying only on
its exit code and `--json` events.

1. MG-REQ-0741.1: the lease (MG-REQ-0734), the limits (MG-REQ-0739), the alerts and the
   breach check at the end of a run (MG-REQ-0732.1) are the run's own and need no scheduler.
   Retries, the brake and coalescing are the scheduler's, or the orchestrator's.

- Kind: behavior
- Verify: test `mg_req_0741_run_is_orchestrator_agnostic`
- Decision: 0131
