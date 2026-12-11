# 0093 · Environments: the core in phase 0.7, the rest with `mergus dev` in phase 0.8

- Status: accepted
- Date: 2026-12-10
- Context for: phase 0.7 (`environments/environments.md`, `environments/promotion.md`), #583,
  #600

## Context
MG-REQ-1201 to MG-REQ-1208 left the physical name, the manifest mapping, the write guard,
how a non-prod environment finds prod, the configuration keys and every error code open.
Change classification, the dev sample, cleanup and branch environments each need a design of
their own, and branch environments need `mergus dev` (MG-REQ-1308), which is in phase 0.8.

## Decision
1. **Definition hash.** Code, configuration and output contract as in the fingerprint, plus
   the upstream definition hashes, so that a change makes every dependent a new definition
   and a new physical table. Data versions never enter it.
2. **Physical name** `<logical>__<8 hex>`, with the full hash in the manifest's new optional
   `definition` member, which detects a collision (`MG-1204`). Existing entries are treated
   as changed and move to the new name when next computed. Summaries keep their names.
3. **Write guard.** A non-prod environment never writes a table the prod manifest names; it
   copies prod's entry (`MG-1202` if a plan would write one).
4. **Reuse.** A non-prod run reads prod's pointer in prod's gold; equal definitions are skipped
   with `result_available` and read pinned. Prod with no publication: build all. Prod gold
   unreadable: `MG-1203`, exit 3.
5. **Configuration.** `[environments.<name>]` holds only `gold` in this phase; `prod` always
   exists and defaults to `[gold]`; `--env` defaults to `prod`; an unknown name is `MG-1201`.
6. **Phase 0.8.** MG-REQ-1204, MG-REQ-1205, MG-REQ-1207, MG-REQ-1208 and MG-REQ-1228 move to
   phase 0.8, next to `mergus dev`. Until then a changed model is shown as `changed` by
   `mergus diff`, and every environment reads the project's raw.

## Consequences
- #583 covers MG-REQ-1201, MG-REQ-1202, MG-REQ-1203 and MG-REQ-1206, and may change
  `schemas/mergus_manifest/` (1.2.0), `crates/mergus-contracts/` and `crates/mergus-project/`.
- The error catalog gains `MG-1201` to `MG-1204`.
