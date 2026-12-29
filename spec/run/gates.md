---
id: run-gates
title: Gates checked before any data moves
crate: mergus-plan
phase: "0.4"
status: draft
depends_on: [run-plan]
---

# Gates

All gates run in stage 4, except the schema gate, which runs in stage 6 before any data is
committed (MG-REQ-0720.2). If any blocks, no model runs (from phase 0.10 loads go on, MG-REQ-0756) and each error names the gate, the
model, the step and the fix.

| Gate | Blocks when | Rule |
|---|---|---|
| Type passport | A boundary loses information | MG-REQ-0634 |
| SQL safety | A step reads something undeclared, writes, attaches or uses the network | MG-REQ-0308, MG-REQ-0606 |
| Determinism | Until phase 0.10, a published model uses undeclared non-deterministic operations | MG-REQ-0637 |
| Output contract | Until phase 0.10, the computed schema differs from `contracts/<model>.json` | MG-REQ-0802 |
| Schema gate | Menura `validate` reports errors or new `W0*` warnings | MG-REQ-0232 |
| Storage rules | A guarantee rule of `storage/profiles.md` is violated | MG-REQ-0523 |
| Credentials | A required secret is missing (checked without reading its value) | MG-REQ-0721 |
| PII | A column labelled `pii` has no decision; until phase 0.10, a gold column labelled `pii` with decision `allow` has no model `allow`, and from then on a column that Pauta asks about does not say (`T116`) | MG-REQ-0146, MG-REQ-1036, MG-REQ-1038 |

### MG-REQ-0720 · Every gate runs before execution

Mergus MUST evaluate every gate of this table in stage 4 and MUST NOT start stage 5 if any
gate blocks.

1. MG-REQ-0720.1: a gate that the current phase does not check yet is reported as not
   applicable with the phase that checks it: SQL safety 0.6, PII 0.6, Output contract 0.8,
   Storage rules 0.10.
2. MG-REQ-0720.2: the schema gate is the exception. It needs the storage types of the gold
   relations, which exist only once stage 5 has computed them, so it runs in stage 6, step 1
   (MG-REQ-0901), on the `catalog_schema` the candidates would produce. Stage 4 reports it as
   checked in stage 6. A blocked schema gate ends the run as MG-REQ-0232 says, with exit code
   5 and nothing committed. The current phase is 0.5 once this check runs; until then it stays
   0.4.

- Kind: behavior
- Verify: test `mg_req_0720_blocked_gate_prevents_execution`

### MG-REQ-0721 · Credentials checked without reading them

The credentials gate MUST confirm that every required secret reference resolves, without
reading or printing its value.

- Kind: behavior
- Verify: test `mg_req_0721_secret_existence_checked_only`

### MG-REQ-0722 · All gate errors together

Stage 4 MUST report the errors of every gate in one output, not only the first gate that
blocks.

- Kind: behavior
- Verify: test `mg_req_0722_all_gate_errors_reported`
