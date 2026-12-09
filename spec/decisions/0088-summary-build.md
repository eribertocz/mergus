# 0088 · How summaries are built and published

- Status: accepted
- Date: 2026-12-09
- Amends: 0063 (summaries wait for the coverage grain)
- Context for: phase 0.6 (`contracts/menura-inputs.md` MG-REQ-0237, `contracts/manifest.md`
  MG-REQ-0258.2, `publish/sequence.md` MG-REQ-0901), #481, #559

## Context
#481 builds summaries from the `summary` checks of `integrity_checks`. MG-REQ-0237 stated the
bindings but not the range of periods, when a summary is rebuilt, where its rows go, how
`aggregate_build` is filled, nor what happens when the base cannot support a summary. Decision
0063 also promised that MG-REQ-0258.2 would let the manifest pin the snapshot after step 4;
that text was never written.

## Decision
1. **Whole rebuild.** A summary is rebuilt over every period of its base, widened to whole
   periods of its coverage grain, whenever the publication writes its base or its definition
   changed. Otherwise it is carried over. An incremental rebuild of only the changed periods is
   left for later: it needs the previous `built_from` and the periods the run wrote, and a
   whole rebuild is always correct.
2. **A summary is a gold table.** It is a manifest table like a model's, named by its catalog
   relation, with the check's `definition_hash` as its definition version. Its relation enters
   `catalog_schema` once built; the schema gate of step 1 does not see it, which Menura accepts.
3. **Two snapshots.** Step 2 commits the models and step 4 the summaries, each in one DuckLake
   snapshot. The manifest pins the second, which holds the unchanged tables of the first.
4. **Base that cannot support a summary.** A base with no partitions, or whose partition grain
   does not group exactly into the coverage grain, can never give Menura evidence (CAT-7.2,
   condition 1). The run fails, naming both grains, rather than publish a summary nobody can
   use. An empty base gives an empty summary that is omitted from the state.
5. **Incomplete build or check.** As CAT-7.1.6 and CAT-7.1.9 allow, the summary is omitted from
   the state and counted as withdrawn by MG-REQ-0219.

## Consequences
- #481 implements MG-REQ-0237 with these clauses.
- `strict_integrity` also blocks on a failed summary check, after step 4.
- New error codes follow the usual rule: the next number not yet used in the error catalog.
