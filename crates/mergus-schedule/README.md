# mergus-schedule

Decide when the models run, and keep the state of the schedule.

## What it does

- Runs the schedule of one environment (MG-REQ-0748): once a minute it judges the freshness of
  the gold tables (MG-REQ-0731, MG-REQ-0732) and the triggers (MG-REQ-0733), and starts at most
  one run at a time, as a child process. The triggers that fire while it cannot start one
  coalesce into one pending run (MG-REQ-0735).
- Retries a run that ends with a transient error (MG-REQ-0736), and pauses the schedule after
  repeated failed runs (MG-REQ-0737).
- Keeps its state in a file that survives a restart (MG-REQ-0749), and refuses a second
  scheduler of the environment with `MG-0717`.
- Tells the state of the schedule for `mergus schedule status` (MG-REQ-0750), and why a table
  ran, waits or is held for `mergus why`.

## What it does not

- It does not run a cycle: the run it starts is a process of the binary, and `mergus-cycle` is
  not among its dependencies.
- It does not read the project, the ops tables, the sources or gold: the caller gives them
  through `ScheduleWorld`.
- It does not check a source or judge freshness: `mergus-load` and `mergus-publish` do.
