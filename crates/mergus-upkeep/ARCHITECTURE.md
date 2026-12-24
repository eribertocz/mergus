# mergus-upkeep architecture

## Main types

| Item | Role |
|---|---|
| `UpkeepPorts` | The files and the two DuckDB it uses |
| `State` | The state roots of a project: `check`, `mark`, `migrate`, `restore` |
| `Migrated` | The versions a migration started from and ended at, and the paths it changed |
| `deprecated`, `rewrite`, `Rewriting` | The deprecated forms of the files, and their rewriting |
| `references` | Every secret reference of the files, with its form |
| `audit_chain`, `environment_chain` | The walks of the hash chains |
| `verify`, `CopyToVerify` | The check of a stopped copy |
| `find_rollback`, `roll_back`, `RollbackPlan`, `RollbackError` | The pointer of an environment moved back to an earlier manifest |
| `UpkeepError` | Why the upkeep stopped, with its code |

## Data flow

1. `State::of` lists the state roots: `.mergus/`, the ops directory and the catalog of each
   gold store. Each root carries its version in a marker file.
2. `migrate` reads every document first, plans each `Change`, saves the old bytes in
   `saved`, and writes. A failure before the save changes nothing.
3. `verify` maps each location of `project.toml` onto its directory in the copy, reads the
   markers and the chains there, and opens duplicates of the ops database and of the gold
   catalog in a private directory, which it removes.
4. `rewrite` reads each file once, applies every form in turn and writes only the files whose
   bytes differ.

## Dependencies

- `mergus-catalog`, `mergus-publish`: the documents, their markers and the chain of manifests.
- `mergus-ops`: the version and the migrations of the ops database.
- `mergus-adapter-ducklake`: where each zone of a project keeps its catalog.
- `mergus-project`, `mergus-quality`: the forms of the files, and the checks as tables.
- `mergus-security`: the chain of the audit lines.
- `mergus-contracts`, `mergus-ports`: the manifest and each `Diagnostic`, and every effect.
- `serde_json`, `thiserror`: the documents, and `UpkeepError`.
