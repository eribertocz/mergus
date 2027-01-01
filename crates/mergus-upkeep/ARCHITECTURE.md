# mergus-upkeep architecture

## Main types

| Item | Role |
|---|---|
| `UpkeepPorts` | The files and the two DuckDB it uses |
| `State` | The published documents of a project: `check`, `mark` |
| `references` | Every secret reference of the files, with its form |
| `audit_chain`, `environment_chain` | The walks of the hash chains |
| `verify`, `CopyToVerify` | The check of a stopped copy |
| `find_rollback`, `roll_back`, `RollbackPlan`, `RollbackError` | The pointer of an environment moved back to an earlier manifest |
| `Moving`, `ProjectMove`, `Side`, `Copied`, `MoveError` | The move of a catalog and of operations to the other kind (MG-REQ-0535) |
| `Renamed`, `Rename`, `RenameError` | What a rename reads, the lines that it changes, and why there is none |
| `Renaming` | A rename done in the files and in the store (MG-REQ-0390) |
| `Declaring`, `Drafted`, `DeclareError` | The draft of a declaration, and why there is none (MG-REQ-0609) |
| `diff`, `change_classes`, `ChangeClass` | What compares the manifests of two environments (MG-REQ-1221) |
| `UpkeepError` | Why the upkeep stopped, with its code |

## Data flow

1. `State::of` lists the published documents of each environment. They carry their version in a marker
   file. `check` compares it with the version of the binary and writes nothing.
2. `verify` maps each place of `project.toml` outside the folder of the project onto its directory in
   the copy, reads the marker and the chains there, and opens duplicates of operations and of the
   catalog in a private directory, which it removes.
3. A move holds every writer, copies each table of the catalog and of operations to a new place in one
   transaction, compares both sides, and only then writes `project.toml`. The former catalog is
   renamed last, so a command that stops midway leaves one catalog in use and runs again whole.
4. A draft asks DuckDB for the columns of the code over empty tables of the declared types, and the
   store for those of a loaded table. Nothing is written until the caller asks: a file that changed
   since it was read is left as it is.

## Dependencies

- `mergus-catalog`, `mergus-publish`: the documents, their markers and the chain of manifests.
- `mergus-ops`: the state version of operations, and its tables.
- `mergus-adapter-ducklake`: where the store of a project keeps its catalog.
- `mergus-load`: what is known of a loaded table.
- `mergus-project`: the configuration, the declarations and the secret references of its files.
- `mergus-security`: the chain of the audit lines.
- `mergus-contracts`, `mergus-ports`: the manifest and each `Diagnostic`, and every effect.
- `serde_json`, `thiserror`: the documents, and `UpkeepError`.
