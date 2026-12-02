# mergus-catalog

Catalog documents, manifests, pointer compare-and-swap.

## What it does

- Stores the catalog documents (`schema` and `state`) and the manifests of an environment
  under the catalog root `<gold location>/catalog/` (MG-REQ-0245.1), through the
  `FileSystem` port for a local gold or the `ObjectStore` port for an object-store gold.
- Puts a document `{origin, snapshot}` at `<encoded origin>/schema/<encoded snapshot>.json`
  or `<encoded origin>/state/<encoded snapshot>.json`, and a manifest at
  `manifests/<manifest_id>.json` (MG-REQ-0245.2). `encode` keeps ASCII letters, digits, `-`
  and `_`, and percent-encodes every other byte: `ducklake:prod` is `ducklake%3Aprod`
  (MG-REQ-0245.3).
- Writes each document atomically with the conditional write of its port: a create-new write
  (`FileSystem::write_new`) on a local disk, a put-if-absent (`ObjectStore::put_if`) on an
  object store (MG-REQ-0246).
- Never overwrites a stored identifier, even when two writers race: a second write fails
  with `CatalogError::AlreadyExists` and leaves the first as it is (MG-REQ-0245).
- Publishes with `CatalogStore::publish`: writes the new `catalog_schema` if there is one,
  the `catalog_state`, the manifest, and last moves the pointer `envs/<environment>/latest`
  (MG-REQ-0247). The pointer `{manifest_id, moved_at}` moves by compare-and-swap against the
  manifest's `previous_manifest_id`; a publication that loses fails with
  `CatalogError::Conflict`, code `MG-0201`, exit code 4, and moves nothing (MG-REQ-0248).
- Gives the `data_token` of a table from its level (MG-REQ-0251), `readable_until` from the
  publication time and the rollback window, 7 days by default (MG-REQ-0255), and the
  `freshness` of a table with whether it is already stale (MG-REQ-0259).
- Never deletes a document: the store has no delete operation (MG-REQ-0257).
- Seals a `mergus_manifest` document with `seal`: sets `previous_hash` (absent for the first
  manifest, MG-REQ-0253.6), then `hash`, `sha256:` and the SHA-256 of its canonical JSON
  without `hash`, validates it with `validate_manifest` of `mergus-contracts` (MG-REQ-0253),
  and gives its file bytes, the canonical JSON of the whole manifest (MG-REQ-0250).
- Verifies the chain that ends at a manifest with `verify_chain`: it detects a changed, a
  missing, a non-canonical or a wrongly linked manifest.
- Draws a `ManifestId` from the `Random` port: 32 lowercase hexadecimal characters, never
  all zero (MG-REQ-0253.5).
- Refuses a table or catalog location that holds `secret:`, user information, or a query,
  fragment or keyword parameter whose key carries a credential, with `check_location`
  (MG-REQ-0254.1 to MG-REQ-0254.5); `seal` reports it as `ChainError::Location`, code
  `MG-0202`, before the manifest is written (MG-REQ-0254.6).
- Turns the recipe of a storage adapter into the `pin` of a table entry, so a reader reads
  every table at its exact version from the manifest alone (`pin`, `pinned_tables`,
  MG-REQ-0249).
- Gives `catalogs[]` one snapshot per DuckLake catalog, and refuses to seal a manifest whose
  DuckLake tables are not all pinned at their catalog's snapshot (`ducklake_catalogs`,
  `check_catalogs`, MG-REQ-0258).
- Reads a pinned version with `CatalogStore::read_pinned`; a version the storage no longer
  holds fails with `ReadError::Expired`, code `MG-0204`, when a manifest of the environment
  pins it, and with `ReadError::NeverExisted`, code `MG-0205`, otherwise, both exit code 1,
  naming the table and the version (MG-REQ-0252).
- Builds the two documents Menura reads, contract version 1.2.0. `document_id` gives
  `{origin: "<engine>:<environment>", snapshot}` (MG-REQ-0211). `catalog_schema` maps each
  storage type to its logical type, `unsupported` with a warning for a type the table of
  MG-REQ-0215 does not list, and sets `nullable = false` only for the columns the caller
  names as covered by a blocking `not_null` test (MG-REQ-0216). `catalog_state` gives an
  unpartitioned relation `version` with its table's `data_token`, a partitioned one
  `partitions` with its period tokens, and omits `live` tables (MG-REQ-0218, MG-REQ-0219).
- Gives period tokens with `period_tokens`: a changed period gets a new token, an unchanged
  one keeps it, an empty one leaves the list (MG-REQ-0213); `check_data_token` checks that a
  partitioned table's `data_token` changes exactly when a period token changes
  (MG-REQ-0218.2).
- Checks with `check_live_relations` that the relations missing from the state are exactly
  the `live` tables of the manifest, a relation matching the table whose `name` is its
  `source`; otherwise `DocumentError::LiveMismatch` or `UnknownRelation`, code `MG-0208`,
  exit code 10, names the relation (MG-REQ-0219).
- Adds with `add_checks` the `checks` of `catalog_state`: each integrity check that ran, with
  its `status` and, in `verified`, each source at its table's `data_token`. A check that could
  not run is not given, so it is omitted (MG-REQ-0235).
- Copies `model_hash` and `definition_hash` verbatim from Menura's documents with
  `copy_hash`; it never computes them (MG-REQ-0214).

## What it does not

- It does not fill the manifest, nor read the storage types, the blocking `not_null` tests
  or the period row counts: the caller gives them.
- It does not ask the adapter for a recipe, nor compute the level of a table, nor which
  tables a publication wrote: the caller gives them.
- It does not resolve the gold location from `project.toml`; the caller gives it.
- It gives a user-facing code only to a lost race, a refused location, a malformed pointer
  a pinned version that cannot be read and a state that does not match the live tables; the caller reports its other errors with its own
  codes.
