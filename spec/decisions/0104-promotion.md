# 0104 · Promotion moves manifests inside the prod store

- Status: accepted
- Date: 2026-12-13
- Context for: phase 0.8 (`environments/promotion.md`, MG-REQ-1203, MG-REQ-1209, manifest
  1.4.0), #588, #630, decision 0097

## Context
#630 shows that `diff`, `promote` and `rollback` leave their output, codes, Git reading and
manifest members open. Decision 0097 kept mixed manifests (copied `prod` entries next to
computed tables) from publishing, which promotion after `prod` advanced needs.

## Decision
- Promotion copies a manifest, never data: the source must share `prod`'s gold, so the new
  `prod` manifest names the same physical tables, snapshot and documents. An environment with
  its own store cannot be promoted, and the command says so before it starts.
- A manifest records `base_manifest_id`, the `prod` manifest it reused from, and
  `source_commit`, the clean Git commit it was built from (`mergus_manifest` 1.4.0, minor).
  Compare-and-swap is against `base_manifest_id`; the main-branch check is on
  `source_commit`, so what reaches `prod` is what was built from `main`. The branch is
  `[promotion] branch`, default `main`.
- When `prod` moved, `promote` re-plans by running the source environment again, with every
  gate, then promotes that run's manifest; a second move is a retryable conflict.
- Mixed manifests publish in the `prod` store when every copied table is unchanged at the new
  snapshot (MG-REQ-1209.1); environments with their own store keep MG-REQ-1203.5 until the
  developer environments of phase 0.9.
- `diff` reads both manifests, their documents, `ops` and the pinned data; it never reruns a
  gate. Its `--json` is the new contract `mergus_diff` 1.0.0.
- `rollback` goes to the newest earlier manifest that is not withdrawn and inside its
  `readable_until`, after writing the withdrawn marker.
- Codes: `MG-1206` copied table changed (4), `MG-1207` no manifest (1), `MG-1208` source not
  in the `prod` store (1), `MG-1209` not a commit on the main branch (1), `MG-1210` `prod`
  moved twice (4), `MG-1211` nothing to roll back to (1), `MG-1212` rollback target expired (1), `MG-1213` the pointer moved during a rollback (4,
  decision 0130).

## Consequences
#588 is split by command: `diff`, `promote`, `rollback`, after MG-REQ-1204 and MG-REQ-1209.
