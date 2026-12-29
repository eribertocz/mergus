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
| `check_places`, `disks_to_tell` | Where the parts of a project may be (MG-REQ-0538.4), and what only its disk protects |
| `check_stores`, `stores` | The store of an environment and that of `prod`, where the project gives them (MG-REQ-0530) |
| `Intermediates`, `IntermediatePorts` | The stored intermediates (MG-REQ-0526) |
| `StepModels`, `Page` | The steps of a model as models, and the pages of a preview (MG-REQ-0680) |
| `diff`, `promote` | What compares the manifests of environments, and points `prod` to one |
| `Reuse`, `reused` | What an environment reuses from `prod` (MG-REQ-1202) |

## Data flow

1. `read_project` runs every pass whose inputs are valid, identifiers included. Errors are
   grouped by path in layout order, each group by line. Cycles through a `.py` model are
   found on every model's inputs; a `.sql` reference's line is found by its word (#300).
2. `Run::begin` empties `runs/` of the work folder and deletes candidates without `complete.json`
   or a result that opens, reading no rows. Stage 5, on scoped threads, starts the first
   pending step whose inputs finished, while its share is free and none failed. Its work writes into `steps/<model>/`,
   copied batch by batch into a fresh candidate's `result.arrow.tmp`, renamed, then
   completed. A panic fails its step; the first failed step in plan order is returned.
3. One meter adds each batch's rows atomically against the limit. `Run::finish` cleans once,
   returning failures as warnings; `Drop` cleans if `finish` was not called.
4. The tables read from raw come from the extractions of `mergus-load`; a finished run is
   given to `mergus-publish`, which reads its candidates.

`check_places` compares places by the parts of their paths, links followed. A place shared by several
computers holds the name of its project, in the table `mergus.project` or the file
`mergus-project.json`; another name is `MG-0513`. The stores are checked once the run holds its lock
and the lease of its environment, since only one process attaches a SQLite catalog to write it.

## Dependencies

- `mergus-load`: the extractions and the store.
- `mergus-publish`: the previous manifest and the layout of the work zone.
- `mergus-engine-duckdb`, `mergus-engine-polars`: the steps.
- `mergus-adapter`, `mergus-adapter-ducklake`: the store and the stored intermediates.
- `mergus-catalog`: manifests, pointer and leases; `mergus-quality`: the tests of the models.
- `mergus-plan`, `mergus-project`, `mergus-contracts`: the plan, the project, the documents.
- `mergus-ops`, `mergus-security`, `mergus-source`: load rows, secrets and source tables.
- `mergus-ports`: every effect, `CancelToken` and `PortError`.
- `arrow`: the candidates' Arrow IPC files; `serde_json`: `complete.json`; `thiserror`: the errors.
- Dev-dependencies only: `mergus-sim`, the simulated ports; `mergus-ports` with `real`.
