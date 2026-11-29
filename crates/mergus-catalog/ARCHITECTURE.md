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

## Data flow

1. The caller builds a `CatalogStore` with `local(fs, gold)` or `object(store, gold)`; the
   root is `<gold>/catalog/`.
2. `write_document` and `write_manifest` compute the path from the identifier (`layout`),
   then:
   - on a file system: check that the path does not exist, create its directory, write a
     temporary file `.<name>.tmp` next to it, and rename it onto the path;
   - on an object store: check that the key does not exist, then put the object once.
   An existing identifier fails with `AlreadyExists` before anything is written.
3. `read_document` and `read_manifest` read the same path or key.
4. A publication seals a `MergusManifest` with `seal(manifest, previous_hash)`, which
   validates it against its schema and formats, and writes its bytes.
5. `verify_chain(store, head)` reads each manifest from `head` back to the one whose
   `previous_manifest_id` is null. For each, it checks that the file is its canonical JSON,
   that its `manifest_id` is its file name, that its `hash` is the hash of its content, and
   that the `previous_hash` of its successor is its `hash`; the first has neither
   `previous_manifest_id` nor `previous_hash`. A manifest met twice is a loop.

## Dependencies

- `mergus-ports`, without the feature `real`: the `FileSystem`, `ObjectStore` and `Random`
  traits.
- `mergus-contracts`: the generated `mergus_manifest` types, `validate_manifest`,
  `canonical_json` (MG-REQ-0208) and SHA-256 (MG-REQ-0186).
- `serde_json`: manifests are JSON values.
- `thiserror`: the error types.
