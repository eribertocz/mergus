# 0092 · Forcing the schema gate; executor-only summaries move to phase 0.11

- Status: accepted
- Date: 2026-12-10
- Context for: phase 0.7 (`contracts/menura-inputs.md` MG-REQ-0233, MG-REQ-0238), #582, #599

## Context
MG-REQ-0233 named a journal, an identity and a report that no rule defined, and gave no
command, no error for a missing reason and no output for a forced publication. MG-REQ-0238
named an "executor identity" that belongs to the four identities, which decision 0090 moved to
phase 0.11, and a local DuckLake has no grants to enforce it with.

## Decision
1. **Forcing reuses what exists.** The journal is the one of MG-REQ-1102, the identity is the
   actor of MG-REQ-1108, and the report is the gate's own findings emitted as warnings. One
   new warning, `MG-0214`, carries the reason. Only `mergus run` takes the options, because
   only a run publishes. A bad combination is the invalid command line `MG-1301`.
2. **Force is narrow.** It lowers the schema gate's findings only; it never skips Menura's own
   failure or any other gate.
3. **MG-REQ-0238 moves to phase 0.11**, with the identities (decision 0090) and the cloud
   catalogs that can grant reads per identity.

## Consequences
- #582 implements MG-REQ-0233 only and depends on #579 (journal) and #586 (actor, MG-REQ-1108).
- The error catalog gains `MG-0214`, a warning, exit code unchanged.
