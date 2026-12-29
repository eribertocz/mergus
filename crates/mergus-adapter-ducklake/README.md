# mergus-adapter-ducklake

DuckLake storage adapter.

## What it does

- Implements the `StorageAdapter` trait of `mergus-adapter` over one DuckLake catalog, through
  the `Database` port of `mergus-ports` only (MG-REQ-0194).
- Declares native versioning, multi-table transactions, the write modes append and replace,
  and the Arrow types it stores exactly.
- `write` stages rows in tables of the connection's in-memory database, outside the catalog:
  readers of the published version never see them (MG-REQ-0286).
- `commit` moves every staged table into the catalog in one transaction and returns the new
  snapshot id; on failure it rolls back and publishes nothing.
- `read_at` reads a table at a snapshot, and fails with `AdapterError::VersionUnavailable`
  when the snapshot has expired or does not exist (MG-REQ-0252).
- `expire` expires the snapshots that are not the newest, not live and not inside the
  rollback window, then deletes their files (MG-REQ-0288).
- Gives the one store of a project (MG-REQ-0532) from its `[warehouse]`, as `mergus-project` has read
  it:

  | Catalog | Attached as | Data files | Computers |
  |---|---|---|---|
  | SQLite, the default | `ducklake:sqlite:<store>/catalog.sqlite` | `<store>/data/` | one |
  | PostgreSQL | `ducklake:postgres:<value of the secret>`, schema `warehouse` | the folder of `data` | several |

  Raw, the stored intermediates and gold are schemas of it, so one transaction writes the rows of a
  load and its mark (MG-REQ-0542).
- Creates a store encrypted or not, as the project says (MG-REQ-0543), and gives the statements that
  open it in other programs (`opening_statements`, MG-REQ-0544.4).

## What it does not

- It does not check the keys of `[warehouse]`: the schema of `mergus-project` does.
- It does not implement the replace-period and merge-by-key write modes.
- It does not find live versions itself: until manifests exist, the caller passes them.
- It never depends on the `duckdb` crate.
