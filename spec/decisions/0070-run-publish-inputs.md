# 0070 · What a publishing run needs

- Status: accepted
- Date: 2026-12-05
- Context for: phase 0.5 (`run/stages.md` MG-REQ-0719.4 to .6), #441, #442

## Context
MG-REQ-0719 made `run` publish but did not say where the Ossie model comes from, or what a
run does without `[gold]`, without gold models or with a `cloud` gold (#442).

## Decision
- The model is the file `ossie/latest` names in the project, as MG-REQ-0231 stores it. A
  run that would publish without one fails before executing. The schema gate
  (MG-REQ-0232) and the integrity checks need it, and the manifest's `model_hash` comes from it.
- Without `[gold]` or without a gold model, a run executes as in 0.4 and publishes nothing.
- A `cloud` gold is refused before execution in 0.5. Its catalog needs an object store that
  no rule of 0.5 defines.

## Consequences
- Projects of 0.4 still run unchanged. They publish once they add `[gold]`, gold models
  and an Ossie model.
- `init --demo` (MG-REQ-1302) must ship `ossie/latest` and its model file.
- Rejected: publishing with no integrity checks and a sentinel `model_hash`, because a
  manifest would claim checks that never ran. Also rejected: an empty manifest for a project
  without gold models, because it moves the pointer with nothing to read.
