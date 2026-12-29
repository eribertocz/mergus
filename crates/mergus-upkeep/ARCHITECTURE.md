# mergus-upkeep architecture

## Main types

| Item | Role |
|---|---|
| `UpkeepPorts` | The files and the two DuckDB it uses |
| `State` | The state roots of a project: `check`, `mark` |
| `references` | Every secret reference of the files, with its form |
| `audit_chain`, `environment_chain` | The walks of the hash chains |
| `verify`, `CopyToVerify` | The check of a stopped copy |
| `find_rollback`, `roll_back`, `RollbackPlan`, `RollbackError` | The pointer of an environment moved back to an earlier manifest |
| `UpkeepError` | Why the upkeep stopped, with its code |

## Data flow

1. `State::of` lists the state roots: `.mergus/`, the ops directory and the catalog of each
   gold store. Each root carries its version in a marker file, and the ops database in a row of
   `ops.contract`. `check` compares each with the version of the binary and writes nothing.
2. `verify` maps each location of `project.toml` onto its directory in the copy, reads the
   markers and the chains there, and opens duplicates of the ops database and of the gold
   catalog in a private directory, which it removes.

## Dependencies

- `mergus-catalog`, `mergus-publish`: the documents, their markers and the chain of manifests.
- `mergus-ops`: the state version of the ops database.
- `mergus-adapter-ducklake`: where each zone of a project keeps its catalog.
- `mergus-project`: the configuration and the secret references of its files.
- `mergus-security`: the chain of the audit lines.
- `mergus-contracts`, `mergus-ports`: the manifest and each `Diagnostic`, and every effect.
- `serde_json`, `thiserror`: the documents, and `UpkeepError`.
