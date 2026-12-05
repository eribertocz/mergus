# 0068 · `mergus run` runs stage 6 from 0.5

- Status: accepted
- Date: 2026-12-04
- Context for: phase 0.5 (`run/stages.md` MG-REQ-0710.3, MG-REQ-0719), #385, #435

## Context
MG-REQ-0710.3 said a run ends with candidates "until a phase adds publication". Phase 0.5
specified stage 6 (`publish/sequence.md`) but no rule made a run call it, and no rule asked
Mergus to build the checks and documents stage 6 takes from its caller. So MG-REQ-0103 could
not be tested on a real publication (#435), and `init --demo` (MG-REQ-1302) could not publish.

## Decision
A new rule, MG-REQ-0719, makes `run` and `backfill` run stage 6 after a stage 5 with no
failed step, publishing the project's gold models at their published names and building the
tests, checks and catalog documents itself. MG-REQ-0710.3 now points to it.

## Consequences
- A new `impl` issue in `mergus-runtime` and `mergus-cli` implements it. It extends
  `mg_req_0103_only_gold_in_catalog` to a real run. #386 depends on it.
- #385 tests MG-REQ-0103 on the parts that exist (option 2 of #435).
- Rejected: leaving publication to 0.6, because 0.5's release gate (`init --demo` publishes)
  needs it.
