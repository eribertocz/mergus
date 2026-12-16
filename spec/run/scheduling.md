---
id: run-scheduling
title: Freshness, triggers, locking, retries and explanations
crate: mergus-runtime
phase: "0.8"
status: draft
depends_on: [run-stages, run-plan, project-project-toml, observability-insight]
---

# Scheduling

The user declares how fresh data must be, not when to run. A model's `fresh` target is the
main trigger; `[[triggers]]` add fixed times and source checks. Every scheduled run is the
same `mergus run --env <env>` a person or an external orchestrator starts, and it computes
only what changed (MG-REQ-0712).

```toml
[schedule]
time_zone = "America/Lima"   # zone of every cron expression; default "UTC"
pause_after = 3              # consecutive failed runs before the schedule pauses; default 3

[[triggers]]
name = "weekday_morning"
cron = "0 6 * * 1-5"         # at 06:00, Monday to Friday

[[triggers]]
name = "new_orders"
source = "orders"            # a source declared in sources/
every = "5 minutes"          # how often it is checked for new data; default "15 minutes"
```

| Key | Type | Default | Meaning |
|---|---|---|---|
| `[schedule] time_zone` | IANA time zone name | `"UTC"` | Zone in which every `cron` is read |
| `[schedule] pause_after` | integer from 1 to 100 | `3` | Consecutive failed runs that pause the schedule (MG-REQ-0737) |
| `[[triggers]] name` | name of MG-REQ-0305 | required | Names the trigger in `why`, `schedule status` and alerts |
| `[[triggers]] cron` | cron expression | — | Starts a run at the times it matches |
| `[[triggers]] source` | name of a declared source | — | Starts a run when the source has new data |
| `[[triggers]] every` | duration (MG-REQ-0384) | `"15 minutes"` | How often a `source` trigger is checked; with `source` only |

| Trigger | Declared as | Phase |
|---|---|---|
| Manual or external orchestrator | `mergus run` | 0.2 |
| Freshness | `fresh` of a published model | 0.8 |
| Fixed times | `[[triggers]]` with `cron` | 0.8 |
| New source data, new files | `[[triggers]]` with `source` | 0.8 |
| Another project published | — | 1.5 |

### MG-REQ-0731 · Freshness drives runs

A published model with `fresh` MUST be run when its age is about to exceed the target, and
MUST NOT be computed again when its inputs have no new data.

1. MG-REQ-0731.1: a published model is due when the scheduler's clock plus the expected
   duration reaches its `data_as_of` (MG-REQ-0259.1) plus `fresh`. The expected duration is
   the median `duration_ms` of the environment's last 10 `ops.runs` rows of command `run` and
   status `succeeded`, when there are at least 3; otherwise a tenth of `fresh`. A model with
   `fresh` that the current manifest does not hold is due at once.
2. MG-REQ-0731.2: when a model is due, the scheduler starts a run of the environment
   (MG-REQ-0748.4). That run extracts and plans as any run does, so a model whose inputs did
   not change is skipped (MG-REQ-0712) and intermediate models are computed only as inputs of
   what the run computes.
3. MG-REQ-0731.3: a due model that a scheduled run skipped is not due again for 15 minutes.

- Kind: behavior
- Verify: test `mg_req_0731_fresh_runs_only_with_new_data`
- Decision: 0131

### MG-REQ-0732 · Freshness breach

A published model older than its `fresh` target MUST raise an incident and be marked in the
manifest's quality state.

1. MG-REQ-0732.1: the scheduler checks, at every tick, each table of the current manifest
   that has `fresh`; a table whose age exceeds it opens a `freshness_breach` incident with
   `MG-1105` (MG-REQ-1124.2, MG-REQ-1125.1), whose `run_id` is the current manifest's. The
   end of every run checks the same.
2. MG-REQ-0732.2: no manifest is written to mark a breach: the next publication carries
   `health.status` `stale` while the age still exceeds `fresh` (MG-REQ-0259.3).
3. MG-REQ-0732.3: one incident stays open per table while the breach lasts (MG-REQ-1125.2);
   it is resolved by the first check that finds the table fresh again (MG-REQ-1125.3).

- Kind: behavior
- Verify: test `mg_req_0732_freshness_breach_recorded`
- Decision: 0131

### MG-REQ-0733 · Triggers

Triggers MUST be declared in `project.toml` `[[triggers]]`, in standard cron and TOML syntax,
and every `source` trigger MUST respect its `every` as a minimum pause.

1. MG-REQ-0733.1: a trigger has `name` and exactly one of `cron` and `source`; `every` only
   with `source`, from 1 minute, in the form of MG-REQ-0384.1 from this phase on (it has no
   older form). Names are unique. `time_zone` is a name of the IANA time zone
   database.
2. MG-REQ-0733.2: `cron` is the five-field expression of POSIX `crontab`: minute (0–59), hour
   (0–23), day of month (1–31), month (1–12), day of week (0–7, 0 and 7 Sunday), separated by
   one space; each field is `*`, a number, a range `a-b`, a list `a,b`, or a step `*/n` or
   `a-b/n`. When both day fields are other than `*`, a day matching either one matches. No
   names, seconds or `@` forms.
3. MG-REQ-0733.3: a `cron` trigger fires once at each minute it matches, read as wall-clock
   time in `time_zone`. A local minute skipped by a daylight-saving change does not fire; a
   repeated one fires at its first occurrence.
4. MG-REQ-0733.4: a `source` trigger checks its source every `every`, and fires when the
   source has new data: a file source (`extract/files.md`) when a file is listed whose path or
   modification time the previous check did not list; another source when the largest value
   of an `incremental` column, asked of the source, is greater than the `watermark_after` of
   its last load (MG-REQ-0413). A source without `incremental` and not of files cannot be a
   trigger. The first check after the scheduler starts fires when the source holds data not
   loaded yet.
5. MG-REQ-0733.5: an entry against .1 to .4 is an error `MG-0712`, exit code 1, naming the
   file, the line, the trigger and what to change, raised by `validate` and every command
   that reads `project.toml`.

- Kind: behavior
- Verify: test `mg_req_0733_triggers_combine_and_pause`
- Decision: 0131

### MG-REQ-0734 · One publisher at a time

Only one run MUST publish to an environment at a time, through a lease with expiry and
heartbeat. An expired lease of a dead run MAY be taken by another run.

1. MG-REQ-0734.1: the lease is the document `envs/<environment>/.lease` beside the pointer
   (MG-REQ-0246.1): the canonical JSON of {`run_id`, `command`, `host`, `pid`, `acquired_at`,
   `expires_at`}. It is taken before the first extraction by `run`, `backfill`, `promote` and
   `rollback`, by creating it only when absent (an exclusive create on a local disk, a write
   conditional on absence on an object store), and removed by the finalizer.
2. MG-REQ-0734.2: the holder renews it every 30 seconds with `expires_at` two minutes ahead,
   by a write conditional on the version it wrote last.
3. MG-REQ-0734.3: clocks of two machines are never compared alone. A lease that names this
   host and a `pid` that is not running is dead. Any other lease whose `expires_at` is past by
   the reader's clock is read again after 35 seconds: it is dead only when its version did
   not change meanwhile. A dead lease is replaced by a write conditional on the version read.
4. MG-REQ-0734.4: a command that finds a live lease stops before any change with `MG-0713`,
   exit code 3, retryable, naming the `run_id`, `command`, `host` and `expires_at` it holds.
5. MG-REQ-0734.5: a run that could not renew its lease stops before moving the pointer with
   `MG-0714`, exit code 4, retryable; nothing is published.

- Kind: behavior
- Verify: test `mg_req_0734_single_publisher_lock`
- Decision: 0131

### MG-REQ-0735 · Triggers during a run coalesce

Triggers received during a run MUST be merged into at most one pending run, which processes
everything new.

1. MG-REQ-0735.1: a trigger that fires, or a model that becomes due, while the environment's
   lease is live adds its reason to the one pending run of the schedule state (MG-REQ-0749);
   a second pending run is never recorded.
2. MG-REQ-0735.2: when the lease is free the scheduler starts the pending run once; its
   reasons are the run's reasons in `why` (MG-REQ-0740).

- Kind: behavior
- Verify: test `mg_req_0735_triggers_coalesce`
- Decision: 0131
