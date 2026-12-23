# mergus-cycle architecture

## Main types

| Item | Role |
|---|---|
| `read_project`, `ReadPorts`, `ReadError`, `FileErrors` | Stage 1, and its errors by file |
| `CyclePorts`, `ProjectView`, `seen` | The ports of a cycle, and the project as one environment sees it |
| `plan_project` | Stages 2 and 3, with the available candidates |
| `plan_run`, `check_run`, `select` | The plan of a run, its gates, and the models it is asked for |
| `run_stages`, `Stage`, `RunProgress` | Stages 4 and 5 of a run, and who follows them |
| `preview_step` | The rows of one step, computed apart from every run |
| `Stop`, `CycleError` | Why a part of the cycle gives nothing |
| `Run`, `Adopted`, `Executed` | One run: scratch, candidates, the adopted plan, stage 5 |
| `Work`, `ModelWork`, `StepContext`, `SqlWork`, `SqlInput` | What stage 5 runs beyond the plan |
| `RunError` | Why a cycle failed, with its code |
| `Limits`, `Limit`, `LimitStop`, `RunReport` | Run limits and their stop; the finalizer's report |
| `check_storage` | The `StorageProblem`s of raw and gold (MG-REQ-0501) |
| `StorageProblem` | One problem: code, file, line, key and message |
| `Intermediates`, `IntermediatePorts` | The stored intermediates (MG-REQ-0526) |
| `StepModels`, `Page` | The steps of a model as models, and the pages of a preview (MG-REQ-0680) |
| `Scheduler`, `ScheduleWorld`, `ScheduleState`, `tick` | The schedule process and its state (MG-REQ-0748, MG-REQ-0749) |
| `diff`, `promote` | What compares the manifests of environments, and points `prod` to one |
| `Reuse`, `reused` | What an environment reuses from `prod` (MG-REQ-1202) |

## Data flow

1. `read_project` runs every pass whose inputs are valid, identifiers included. Errors are
   grouped by path in layout order, each group by line. Cycles through a `.py` model are
   found on every model's inputs; a `.sql` reference's line is found by its word (#300).
2. `Run::begin` empties `.mergus/work/runs/` and deletes candidates without `complete.json`.
   Stage 5, on scoped threads, starts the first pending step whose planned inputs finished,
   while fewer than `max_parallel` run and none failed. Its work writes into `steps/<model>/`,
   copied batch by batch into a fresh candidate's `result.arrow.tmp`, renamed, then
   completed. A panic fails its step; the first failed step in plan order is returned.
3. One meter adds each batch's rows atomically against the limit. `Run::finish` cleans once,
   returning failures as warnings; `Drop` cleans if `finish` was not called.
4. The tables read from raw come from the extractions of `mergus-load`; a finished run is
   given to `mergus-publish`, which reads its candidates.

`check_storage` compares raw and gold. Locations are compared by their parts between `/` or
`\`, ignoring empty and `.` parts, so `lake` and `./lake/` are the same location and
`lake/raw` lies inside `lake` but `lake/rawgold` does not. Locations are compared when both
zones are `local` or `shared`, or both `cloud`; catalog secrets when both are `cloud`.

## Dependencies

- `mergus-load`: the extractions, raw's catalog and the checks of the `source` triggers.
- `mergus-publish`: the freshness of gold, the previous manifest and the layout of the work zone.
- `mergus-engine-duckdb`, `mergus-engine-polars`: the steps.
- `mergus-adapter`, `mergus-adapter-ducklake`: the zones and the stored intermediates.
- `mergus-catalog`: manifests, pointer and leases; `mergus-quality`: the tests of the models.
- `mergus-plan`, `mergus-project`, `mergus-contracts`: the plan, the project, the documents.
- `mergus-ops`, `mergus-security`, `mergus-source`: load rows, secrets and source tables.
- `mergus-ports`: every effect, `CancelToken` and `PortError`.
- `arrow`: the candidates' Arrow IPC files; `serde_json`: `complete.json` and the state of the
  schedule; `thiserror`: the errors.
- Dev-dependencies only: `mergus-sim`, the simulated ports; `mergus-ports` with `real`; `jiff`.
