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
- Turns the storage of each zone of `project.toml` (`[raw]`, `[gold]`, `[ops]`), as
  `mergus-project` has validated it, into what DuckLake needs, from `location` alone
  (MG-REQ-0521):

  | `profile` | Catalog | Data files | Clients |
  |---|---|---|---|
  | `local` | `ducklake:<location>/catalog.ducklake` | `<location>/data/` | one process |
  | `shared` | `ducklake:sqlite:<location>/catalog.sqlite` | `<location>/data/` | several local processes |
  | `cloud` | `ducklake:postgres:<value of the secret catalog>` | `<location>` | several, remote |

  `catalog` and `data_path` override the defaults (MG-REQ-0521.2). The catalog names the one
  extension it needs besides `ducklake`: `sqlite` or `postgres` (MG-REQ-0521.3).
- Attaches a catalog encrypted through `Encrypted`, and tells the refusal of an unencrypted
  one with `is_unencrypted` (MG-REQ-0515).

## What it does not

- It does not check the keys of a zone: the schema of `mergus-project` rejects an unknown
  key or profile, a missing `profile` or `location`, and a `cloud` zone without a `catalog`
  secret reference.
- It does not implement the replace-period and merge-by-key write modes.
- It does not find live versions itself: until manifests exist, the caller passes them.
- It never depends on the `duckdb` crate.
