# 0060 · Manifest member types: null is absent, versions are strings

- Status: accepted
- Date: 2026-11-29
- Answers: spec-defect #356
- Amends: 0057 (manifest, `previous_hash`)
- Context for: phase 0.5 (`contracts/manifest-schema.md`)

## Context
The schema subset of `schemas/README.md` closes every object and gives every node one type,
with no pattern and no union. The manifest rules named members without types (`catalogs[]`,
`freshness`, `data_version`, `data_token`, the pin versions, `document_id`), called several of
them null, and gave `data_version` no meaning. `schemas/mergus_manifest/v1/schema.json` could
not be written without guessing.

## Decision
1. **Types (MG-REQ-0253.6).** `contracts/manifest-schema.md` gives every member of the
   manifest, of its objects and of the pointer a type, and says when it is absent. It holds
   MG-REQ-0253, moved from `contracts/manifest.md` unchanged in number, because that file had
   no room under the 300-line limit.
2. **Null is absent (MG-REQ-0253.6).** One type per node cannot say "string or null". A member
   a rule calls null (`previous_manifest_id`, `previous_hash`, `data_token` and `row_count` of
   level F, `pin.version` of `connect`, `health.reason`, `freshness.data_as_of`,
   `freshness.fresh`) is left out of the document. The meaning is unchanged; the generated
   type is an `Option`, as for MG-REQ-0296.4. The text "null" in decision 0057 for
   `previous_hash` now reads "absent".
3. **Versions are strings (MG-REQ-0253.7).** Snapshot ids, Delta versions, `data_version`,
   version tokens and `document_id.snapshot` hold decimal digits as a string, as the adapter
   recipe already does (MG-REQ-0298.3). The manifest is hashed as RFC 8785 JSON, whose numbers
   are exact only up to 2^53, and Iceberg snapshot ids are 64-bit and often larger.
4. **`data_version` (MG-REQ-0253.7)** is the version the entry's pin reads. It is absent for
   levels C, C+ and F, which have no native version.
5. **Formats (MG-REQ-0253.8).** Ids, times and hashes reuse the formats of `run_id`, event
   `timestamp` and `hash`; `model_hash` is copied from `integrity_checks`. The subset cannot
   carry a pattern, so `mergus-contracts` checks formats and the members of each pin `kind`
   before emitting, as it already does for event types.
6. A table built from no raw load (seeds only) has no `data_as_of`.

## Consequences
- The schema issue writes nullable members as optional properties and versions as strings.
- Readers of the manifest test for a missing member, not for `null`.
