# 0097 · Mixed environment manifests wait for phase 0.8

- Status: accepted
- Date: 2026-12-11
- Context for: phase 0.7 (`environments/environments.md` MG-REQ-1203), #583, #617

## Context
A manifest of a non-prod environment that holds both copied `prod` entries and tables it wrote
breaks MG-REQ-0258.1 in a shared store (two snapshots of one catalog), and in its own store
stage 6 cannot describe, test or check the copied tables, which live in `prod`'s catalog.
Every fix (several snapshots per catalog, re-pinning, attaching `prod` read-only in stage 6)
changes the manifest contract or the publication sequence.

## Decision
Until phase 0.8, such a run stops after stage 5 with the warning `MG-1205` and publishes
nothing; its results stay in work. Runs that only reuse or only compute publish as before. The
full design comes with the rest of environments in phase 0.8.

## Consequences
- #583 implements MG-REQ-1203.5 and the code `MG-1205`.
- Promotion of such an environment waits for phase 0.8.
