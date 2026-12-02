# 0063 · Summaries wait for the coverage grain

- Status: accepted
- Date: 2026-12-02
- Amends: 0053, 0057 (summary build in phase 0.5)
- Context for: phase 0.5 (`contracts/menura-inputs.md`, MG-REQ-0237), #407, #408

## Context
Menura CHK-5.6 binds `period_from` and `period_to` to whole periods of the summary's coverage grain
G. G is only in the Ossie model. Mergus must not parse the model (MG-REQ-0231), and the checks of
`integrity_checks` 1.4.0 do not carry G or the base relation. Week, month, quarter and year
boundaries do not align, so no fixed range is correct without G. Building summaries also needs a
gold commit after step 2 (MG-REQ-0901 step 4), while MG-REQ-0258.2 allows one commit per
publication.

## Decision
1. **Now.** MG-REQ-0237 moves to phase 0.6 (MG-REQ-0237.3): 0.5 builds no summary, runs no
   check of kind `summary`, writes no `aggregate_build`, and does not publish summary relations.
2. **Then.** Menura adds the coverage grain and the base relation to each `summary` check in a
   minor release. Mergus moves its pin to that release. In the same change, MG-REQ-0258.2 lets
   the manifest pin the snapshot after step 4, which holds the unchanged data of step 2 and the
   summaries.

## Consequences
- #379 implements every check except kind `summary`.
- Phase 0.6 depends on the Menura release listed in `roadmap.md` §5.
- The source of truth for G stays in the model. Options B (G duplicated in `project.toml`) and
  "rebuild everything" were rejected: B can drift from the model, and the other cannot align.
