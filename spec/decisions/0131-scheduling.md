# 0131 · Scheduling specified in full: one process, two trigger kinds, a lease

- Status: accepted
- Date: 2026-12-16
- Context for: `run/scheduling.md`, `run/scheduler.md`, MG-REQ-0385, #609, #589, #590, #739.
  Completes decision 0096.

## Context
Decision 0096 moved scheduling to phase 0.8 "to be specified in full before its issues
start". It was not, and #589 stopped again on the fifteen questions of #609. The owner asked
for a design with fewer parts, nothing invented, standard TOML and cron, and every TOML key
documented well enough to generate a complete manual.

## Decision
- One process, `mergus schedule`, per environment (`prod` or `staging`), ticking once a
  minute, and starting each run as a child `mergus run` so that a crash of the run never
  takes the scheduler down; `status`, `pause`, `resume`. Projects that use cron or an
  orchestrator never start it (MG-REQ-0748, MG-REQ-0741).
- Freshness is the main trigger, and age is the time since the sources were last checked,
  not since data last changed: a quiet source is not stale. A gold table is due when that age
  plus the median duration of the last runs reaches `fresh` (MG-REQ-0731).
- A scheduled run selects what it needs (`+<model>`, `source:<name>+`), so a one-hour target
  does not extract every source; the plan skips what did not change (MG-REQ-0712). Keys such
  as `only_if_new_data` and `models` are therefore not needed.
- Two trigger kinds in `[[triggers]]`: `cron`, in POSIX five-field syntax with the step of
  cron(5) and one IANA `time_zone` embedded in the binary, and `source`, checked every
  `every` with the protections of an extraction. File arrival is a `source` trigger on a
  files source, which reuses its location and secret (MG-REQ-0733).
- One publisher per environment by a lease document beside the pointer, renewed every 30
  seconds and right before the pointer moves. It is dead when its run is not alive on this
  project, or when it stays unchanged 90 seconds past its expiry, so a clock that differs
  between machines never frees a live lease. A command that meets a live lease stops with
  `MG-0713` and exit code 4, the code of INV-08; the pointer's compare-and-swap stays the
  guarantee (MG-REQ-0734).
- Triggers during a run, a live lease or a pause join one pending run in the schedule state,
  an internal file kept under a lock, whose public views are `schedule status` and `why`
  (MG-REQ-0735, MG-REQ-0749, MG-REQ-0750, MG-REQ-0740, contracts `mergus_schedule` and
  `mergus_why`).
- Exit codes 3 and 4 are retried three times after 1, 2 and 4 minutes with jitter;
  `--retries-left` keeps a retried attempt from alerting, and an external orchestrator can
  pass it too. `pause_after` failed runs pause the schedule; a run that crashed counts
  (MG-REQ-0736, MG-REQ-0737).
- SIGTERM cancels the run at once, so a supervisor's grace period is enough; SIGINT lets the
  run end (MG-REQ-0748.6).
- The per-model limit of MG-REQ-0739 is the option `wall_time`, and it stops the run with exit
  code 1 as MG-REQ-0718 does; the old text said 7, a user's cancel.
- The scheduler writes breach and brake incidents directly into `ops`, outside a run
  (MG-REQ-0748.7, MG-REQ-1102.1).
- Every schema key carries `description`, `default` and `examples`, so the TOML reference is
  generated whole (MG-REQ-0385).
- Codes, reserved in `cli/errors.md`: `MG-0712` invalid trigger or schedule, `MG-0713` live
  lease, `MG-0714` lease lost, `MG-0715` model time limit, `MG-0716` environment not
  scheduled, `MG-0717` a scheduler already runs, `MG-0718` `fresh` on a table with no age.

## Alternatives rejected
- A `files` trigger with its own path: a second place for a location and a credential.
- Keys `only_if_new_data` and `models`: they restate what the plan already does.
- A `time_zone` per trigger, and configurable lease and retry times: more keys than uses.
- A function the caller polls instead of a process: every user would write the loop.
- Running the run inside the scheduler's process: one crash would stop both, unseen.
- Age since data last changed (`data_as_of`): a source with nothing new would loop and
  breach until new rows arrived.
- Exit code 3 for a busy lease: INV-08 gives 4 to a lost concurrent publication, and 3
  would alert as a failed run.
- Marking a breach by publishing a manifest: a manifest states data, not the passing of time.
- Names (`MON`, `@daily`) and seconds in cron: not POSIX, and they differ between tools.

## Consequences
- #589 and #590 are implemented from the two files. #589 adds MG-REQ-0748 to MG-REQ-0750;
  #590 keeps MG-REQ-0736 to MG-REQ-0741.
- The text was reviewed adversarially before merging; the fixes of that review are in it.
- `every` and `wall_time` use the duration form of MG-REQ-0384 one phase before the older
  keys move to it.
- The brake's `run_id` when no run was ever seen (spec-defect #816, 2026-12-20): the scheduler's
  own invocation `run_id`. It always exists, it is in the scheduler's own `run_started` and log
  lines, so an operator can find it, and it keeps `run_id` required in `mergus_alert` 1.0.0
  (no breaking change). Delaying the alert (no alert in a crash loop, the case the brake
  exists for), an optional `run_id` (breaking) and a fresh random one (names nothing) were
  refused.
- The changed inputs of `why` (spec-defect #818, 2026-12-20) are derived from what the ops
  tables keep: a model input by its fingerprint in `ops.steps`, a raw input by a committed load
  with rows since the model was last computed. No plan or input version of an earlier run is
  kept anywhere `why` can read, and keeping one would change a contract for an explanation
  only. A load that rewrote the same rows still counts, which is the honest answer to "what
  may have changed".
