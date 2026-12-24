# mergus-schedule architecture

## Main types

| Item | Role |
|---|---|
| `Scheduler`, `SchedulerPorts` | The schedule process: one tick a minute, one child process at a time |
| `ScheduleWorld` | What it asks of the project, the ops tables, the sources and gold |
| `ScheduleOutput`, `Signals` | Where the lines of its runs go, and how it is told to stop |
| `tick`, `Tick`, `Decision` | What one tick sees and decides, without a port |
| `due_checks`, `DueCheck` | The sources whose triggers are due for a check |
| `ScheduleState`, `ScheduleFiles` | The state of the schedule, and its file and lock |
| `schedule_status`, `StatusFacts` | The document of `mergus schedule status` |
| `why_document`, `WhyFacts`, `WhyRun` | The document of `mergus why` |
| `ScheduleError` | Why the scheduler cannot go on, with its code |

## Data flow

1. `Scheduler` takes the lock of the environment for as long as it runs, and reads its
   `ScheduleState`; a file it cannot read is renamed with the suffix `.broken`, with a warning,
   and the state starts empty (MG-REQ-0749.4).
2. At second 0 of each minute it reads the `Schedule` through `ScheduleWorld`, judges the gold
   tables, and checks the sources `due_checks` names, without the lock of the state, so that
   `pause` and `resume` never wait for a source (MG-REQ-0750.2).
3. `tick`, under the lock of the state, changes the `ScheduleState` and gives the `Decision`; it
   touches no port. Each change is written to a temporary file and renamed.
4. The run to start is a child process, whose lines go to `ScheduleOutput`. How it ends clears
   the run in progress, plans a retry, or counts towards the emergency brake.

## Dependencies

- `mergus-project`: the `Schedule` of `project.toml`, its triggers and its calendar.
- `mergus-load`, `mergus-publish`: what a check of a source and a judged table are.
- `mergus-catalog`: the lease of the environment; `mergus-ops`: the newest run.
- `mergus-contracts`: the documents of `status` and `why`.
- `mergus-ports`: every effect, the child process included.
- `serde_json`: the state file; `thiserror`: the errors.
- Dev-dependencies only: `mergus-sim`, the simulated ports; `jiff`, a time zone.
