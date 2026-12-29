# mergus-adapter-ducklake architecture

## Main types

| Type | Role |
|---|---|
| `DuckLakeAdapter` | The `StorageAdapter` over one attached DuckLake catalog |
| `DuckLakeError` | Why the storage failed, carried by `AdapterError::Storage` |
| `DuckLakeSession` | One attached catalog, whose connection the adapter and the readers of a publication borrow |
| `IntermediateTables`, `StoredRow` | The stored intermediates, in the schema `intermediate` of the store |
| `SqlCatalog` | The catalog of a store and the name it has in messages, which holds no secret |
| `STORE`, `store_catalog`, `manifest_location` | The store of a project as every connection attaches it, and its place as a manifest gives it |
| `opening_statements`, `opening_in_python` | How another program opens the store (MG-REQ-0544.4) |

## Data flow

1. `DuckLakeAdapter::open` opens an in-memory connection of the `Database` port and
   attaches the catalog.
2. `write` creates a staging table `mergus_stage_<n>` in the in-memory database and appends
   the Arrow batches to it. Nothing in the catalog changes.
3. `commit` runs one transaction: for each staged write, it creates the catalog table when
   missing, empties it for replace, and inserts the staged rows by column name. DuckLake
   publishes the transaction as one snapshot, whose id is the `VersionRef`. The staging
   tables are then dropped.
4. `pin_recipe` checks that the snapshot exists, then returns the canonical JSON of
   `format` (`ducklake`), `table` and `version` (the snapshot id in decimal). It holds no
   catalog location.
5. `read_at` checks that the snapshot exists, then reads the table `AT (VERSION => id)` on a
   second connection to the same database, in a thread that hands over one batch at a time.
   The stream never holds more than two batches, and the adapter can write while it is open
   (MG-REQ-0279).
6. `expire` lists the snapshots and their times, keeps the newest, the live ones and those
   younger than the rollback window by the `Clock` port, and expires the rest.
7. `store_catalog` takes the `Warehouse` of `mergus-project`, whose defaults are filled in, and gives
   the metadata of a file of SQLite or of the schema `warehouse` of PostgreSQL, with the folder of
   the data.
8. A publication gives each gold table the name of its declaration as a view, in the same commit
   (`views.rs`). A view that a person made under that name is left as it is (MG-REQ-0532.5).

## Dependencies

- `mergus-adapter`: the trait and its types.
- `mergus-ports`: the `Database` and `Clock` ports.
- `mergus-contracts`: `canonical_json` for the pin recipe.
- `mergus-project`: the `Warehouse` of a project.
- `serde_json`: the pin recipe object.
- `arrow`, without default features: record batches and data types.
- `thiserror`: derives `DuckLakeError`.
