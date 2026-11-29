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
- Writes each document atomically: a temporary file in the same directory, then one rename
  on a local disk; one put on an object store (MG-REQ-0246).
- Never overwrites a stored identifier: a second write fails with
  `CatalogError::AlreadyExists` and leaves the first as it is (MG-REQ-0245).
- Never deletes a document: the store has no delete operation (MG-REQ-0257).
- Seals a `mergus_manifest` document with `seal`: sets `previous_hash` (absent for the first
  manifest, MG-REQ-0253.6), then `hash`, `sha256:` and the SHA-256 of its canonical JSON
  without `hash`, validates it with `validate_manifest` of `mergus-contracts` (MG-REQ-0253),
  and gives its file bytes, the canonical JSON of the whole manifest (MG-REQ-0250).
- Verifies the chain that ends at a manifest with `verify_chain`: it detects a changed, a
  missing, a non-canonical or a wrongly linked manifest.
- Draws a `ManifestId` from the `Random` port: 32 lowercase hexadecimal characters, never
  all zero (MG-REQ-0253.5).
- Refuses a table location that holds a secret reference, a user name or password, or a
  query parameter that carries a credential, with `check_location` (MG-REQ-0254).

## What it does not

- It does not fill the manifest or the catalog documents, nor build a `document_id`.
- It does not move the environment pointer nor order a publication; later 0.5 issues do.
- It does not compute pins or data tokens.
- It does not resolve the gold location from `project.toml`; the caller gives it.
- It gives no user-facing error code yet; the publication that reports its errors does.
