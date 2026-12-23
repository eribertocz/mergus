# mergus-adapter-ducklake architecture

## Main types

| Type | Role |
|---|---|
| `DuckLakeAdapter` | The `StorageAdapter` over one attached DuckLake catalog |
| `DuckLakeError` | Why the storage failed, carried by `AdapterError::Storage` |
| `zone_storage` | The `ZoneStorage` of each zone of a `Configuration` |
| `ZoneStorage` | A zone's profile, location, catalog, data path and clients |
| `Zone` | `raw`, `gold` or `ops` |
| `Profile` | `local`, `shared` or `cloud` |
| `Catalog` | A DuckDB file, a SQLite file or a PostgreSQL secret; its attach string and extension |
| `Clients` | One process, several local processes, or several remote clients |
| `resolve_location` | A location of the project, under its root when relative |
| `Encrypted`, `is_unencrypted` | A `Database` that attaches every catalog encrypted, and its refusal |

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
7. `zone_storage` takes raw, gold and ops in that order and fills in the defaults of the
   profile, then the overrides `catalog` and `data_path`; only a valid configuration is used.

## Dependencies

- `mergus-adapter`: the trait and its types.
- `mergus-ports`: the `Database` and `Clock` ports.
- `mergus-contracts`: `canonical_json` for the pin recipe.
- `mergus-project`: the `Configuration` of the zones.
- `serde_json`: the pin recipe object.
- `arrow`, without default features: record batches and data types.
- `thiserror`: derives `DuckLakeError`.
