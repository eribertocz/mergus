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
- One process, `mergus schedule`, per environment, ticking once a minute, starting one run
  at a time; `status`, `pause`, `resume`. A scheduled run is exactly `mergus run --env`.
  Projects that use cron or an orchestrator never start it (MG-REQ-0748, MG-REQ-0741).
- Freshness is the main trigger. A model is due when the clock plus the median duration of
  the last runs reaches `data_as_of` plus `fresh` (MG-REQ-0731).
- "Only if there is new data" is not a key: every run already skips a model whose inputs did
  not change (MG-REQ-0712). So is "which models": a run computes what is new.
- Two trigger kinds in `[[triggers]]`: `cron`, in POSIX five-field syntax and one IANA
  `time_zone`, and `source`, checked every `every`. File arrival is a `source` trigger on a
  files source: it reuses the declared location and its secret (MG-REQ-0733).
- One publisher per environment by a lease document beside the pointer, renewed every 30
  seconds, dead when its local process is gone or when, past its expiry, it is seen unchanged
  for longer than a renewal, so a clock that differs between machines never frees a live
  lease; a second command stops with `MG-0713`, exit code 3 (MG-REQ-0734). The pointer's
  compare-and-swap stays.
- Triggers during a run join one pending run in the schedule state, an internal file whose
  public views are `schedule status` and `why` (MG-REQ-0735, MG-REQ-0749).
- Exit codes 3 and 4 are retried three times after 1, 2 and 4 minutes with jitter; any other
  failure alerts at once. `pause_after` failed runs pause the schedule (MG-REQ-0736, 0737).
- The per-step limit of MG-REQ-0739 is the model option `wall_time`, and it stops the run with
  exit code 1 as MG-REQ-0718 does. The old text said exit code 7, which is a user's cancel.
- A breach is also checked at every tick, so it is seen when nothing runs (MG-REQ-0732).
- Every schema key carries `description`, `default` and `examples`, so the TOML reference is
  generated whole (MG-REQ-0385).
- Codes: `MG-0712` invalid trigger or schedule, `MG-0713` live lease, `MG-0714` lease lost,
  `MG-0715` model time limit, `MG-0716` `dev` is not scheduled, `MG-0717` a scheduler already
  runs.

## Alternatives rejected
- A `files` trigger with its own path: a second place for a location and a credential.
- Keys `only_if_new_data` and `models`: they restate what the plan already does.
- A `time_zone` per trigger, and configurable lease and retry times: more keys than uses.
- A function the caller polls instead of a process: every user would write the loop.
- Marking a breach by publishing a manifest: a manifest states data, not the passing of time.
- Names (`MON`, `@daily`) and seconds in cron: not POSIX, and they differ between tools.

## Consequences
- #589 and #590 are implemented from the two files. #589 adds MG-REQ-0748 to MG-REQ-0750;
  #590 keeps MG-REQ-0736 to MG-REQ-0741.
- `every` and `wall_time` use the duration form of MG-REQ-0384 one phase before the older
  keys move to it.
