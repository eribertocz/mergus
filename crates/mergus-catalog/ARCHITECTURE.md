# mergus-catalog architecture

## Main types

| Type | Role |
|---|---|
| `CatalogStore` | The documents and manifests under one catalog root, on a `FileSystem` or an `ObjectStore` |
| `DocumentId` | The identifier `{origin, snapshot}` of a catalog document (MG-REQ-0211), the type generated in `mergus-contracts` |
| `DocumentKind` | `Schema` or `State`: the directory of a document |
| `ManifestId` | 32 lowercase hexadecimal characters, not all zero, drawn from `Random` |
| `encode` | The path encoding of MG-REQ-0245.3 |
| `CatalogError` | `AlreadyExists`, `NotFound` or `Port`, with the path or key |
| `seal`, `Sealed` | A validated `MergusManifest` with its `previous_hash` and `hash`, and its file bytes |
| `manifest_hash` | `sha256:<hex>` of the canonical JSON of a manifest without `hash` |
| `verify_chain`, `ChainError` | Walks the chain back from a manifest and reports where it breaks |
| `check_location`, `LocationError` | Refuses a table location that carries a credential |
| `Publication`, `CatalogStore::publish` | The documents and sealed manifest of one publication, written in order, then the pointer swap |
| `CatalogStore::latest` | The manifest the pointer of an environment names |
| `data_token`, `TableData` | The `data_token` of a table entry from its level |
| `freshness`, `TableFreshness` | The `freshness` of a table entry, and whether it is stale at publication |
| `readable_until`, `rfc3339`, `DEFAULT_ROLLBACK_WINDOW` | The times of a manifest |
| `pin`, `PinError` | The `pin` of a table entry from its adapter's recipe |
| `ducklake_catalogs`, `check_catalogs` | `catalogs[]`, one snapshot per DuckLake catalog, and its check |
| `pinned_tables`, `PinnedTable` | How to read every table of a manifest at its pin, from the manifest alone |
| `CatalogStore::read_pinned`, `ReadError` | A pinned read that fails typed when the version expired or never existed |
| `document_id` | The `{origin, snapshot}` of a catalog document, `origin` = `<engine>:<environment>` |
| `catalog_schema`, `SchemaRelation`, `CatalogSchema` | The `catalog_schema` JSON and its warnings for unsupported types |
| `logical_type`, `LogicalType` | The logical type of a storage type |
| `catalog_state`, `Partitioning` | The `catalog_state` JSON from the manifest tables, without the live ones |
| `period_tokens`, `check_data_token` | Period tokens of a partitioned relation and the check of its `data_token` |
| `add_checks`, `CheckState` | The `checks` of `catalog_state`: the integrity checks that ran, at their sources' versions |
| `check_live_relations` | The check that the relations missing from the state are the live ones |
| `copy_hash` | A hash copied verbatim from a Menura document |
| `DocumentError` | Why a catalog document cannot be built or published; `LiveMismatch` is `MG-0208` |

## Data flow

1. The caller builds a `CatalogStore` with `local(fs, gold)` or `object(store, gold)`; the
   root is `<gold>/catalog/`.
2. `write_document` and `write_manifest` compute the path from the identifier (`layout`),
   then:
   - on a file system: create its directory, then one `write_new`, which the port makes
     atomic and refuses when the path exists;
   - on an object store: one `put_if(key, bytes, None)`, refused when the key exists.
   An existing identifier fails with `AlreadyExists` and nothing is written.
3. `read_document` and `read_manifest` read the same path or key.
4. A publication seals a `MergusManifest` with `seal(manifest, previous_hash)`. It refuses
   a `previous_hash` without a `previous_manifest_id` and the other way round, and a table
   or catalog location that carries a credential (`check_location`, MG-REQ-0254); then it
   validates the manifest against its schema and formats, and returns its bytes.
5. `verify_chain(store, head)` reads each manifest from `head` back to the one whose
   `previous_manifest_id` is absent. For each, it checks that the file is its canonical JSON,
   that its `manifest_id` is its file name, that its `hash` is the hash of its content, and
   that the `previous_hash` of its successor is its `hash`; the first has neither
   `previous_manifest_id` nor `previous_hash`. A manifest met twice is a loop.

6. `publish(publication)` reads the pointer and fails with `Conflict` when it does not name
   the manifest's `previous_manifest_id`, before writing anything. Then it writes the
   schema document when one is given, or checks that the one the manifest names is stored;
   the state document; the manifest; and last swaps the pointer. A document already stored
   with the same bytes is kept, so a publication at an unchanged snapshot publishes again
   (MG-REQ-0258.2); different bytes still fail with `AlreadyExists`. The pointer swap:
   - on a file system: under the lock `envs/<environment>/.latest.lock` (`FileSystem::lock`,
     released by the operating system if the process dies, MG-REQ-0248.2), tried again
     every 10 ms for about 2 s while another writer holds it, it reads the pointer again,
     compares it, writes `.latest.tmp` and renames it onto `latest`;
   - on an object store: it reads the pointer again, compares it, and puts the new pointer
     with `put_if(key, bytes, Some(old bytes))`.
   Only a pointer that names another manifest fails with `Conflict` (`MG-0201`). A pointer
   that is not exactly `{manifest_id, moved_at}` fails with `MalformedPointer` (`MG-0203`).

7. A publication turns each adapter recipe {`format`, `table`, `version`} into a `pin`
   {`kind`: `ducklake_snapshot`, `snapshot_id`} with `pin`, and builds `catalogs[]` with
   `ducklake_catalogs`: one entry per distinct `location` of the tables pinned at a DuckLake
   snapshot, refused when two of them are pinned at different snapshots or a level A, A-ext or
   B `data_token` is newer than the snapshot. `seal` runs `check_catalogs`, which also refuses
   a `catalogs[]` entry without a table or listed twice.
8. A reader gets `pinned_tables(manifest)`: for each table its location, physical table and
   version, and the adapter's recipe again with `PinnedTable::recipe`. `read_pinned` calls the
   adapter's `read_at`; on `VersionUnavailable` it walks the chain of the environment from
   its latest manifest back: a version some manifest pins the table at fails with `Expired`
   (`MG-0204`), any other with `NeverExisted` (`MG-0205`). Other adapter errors pass through.

9. The publisher builds `document_id`s, `catalog_schema` from the storage types of the gold
   relations and the columns their blocking `not_null` tests name, and `catalog_state` from
   the sealed manifest's tables and the period tokens of the partitioned ones. The documents
   are `serde_json::Value`s whose member names are the constants of
   `mergus_contracts::names::catalog` (MG-REQ-0207). Before publication it runs
   `check_live_relations(schema, state, manifest)`. A relation's `source` is the manifest
   table's `name`.

## Concurrency

Documents and manifests use the conditional write of the port, so two writers of the same
identifier never both succeed. Two publications of the same environment race on the pointer:
exactly one moves it; the other fails with `Conflict` and leaves it as the winner moved it.
The documents and the manifest a loser wrote stay, unreferenced, because documents are never
deleted (MG-REQ-0257).

The real `write_new` hard-links a flushed temporary file onto the path. FAT, exFAT and many
network or FUSE mounts have no hard links; there it renames the temporary file under a lock
on `.<name>.lock` beside the path, after checking that the path does not exist, which holds
only against writers that take the same lock. On NFS, operating-system locks depend on the
server and the client, so two hosts publishing the same environment on one NFS gold may both
pass the lock. Windows renames atomically on NTFS and releases `LockFileEx` locks when the
process ends; it does not flush directories.

## Dependencies

- `mergus-ports`, without the feature `real`: the `FileSystem`, `ObjectStore` and `Random`
  traits.
- `mergus-contracts`: the generated `mergus_manifest` types, `validate_manifest`,
  `canonical_json` (MG-REQ-0208) and SHA-256 (MG-REQ-0186).
- `mergus-adapter`: `PinRecipe`, `VersionRef` and the `StorageAdapter` of the pinned read.
- `serde_json`: manifests and catalog documents are JSON values.
- `thiserror`: the error types.
