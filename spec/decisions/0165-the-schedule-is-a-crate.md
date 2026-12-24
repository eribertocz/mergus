# 0165 · The schedule is a crate of its own

- Status: accepted
- Date: 2026-12-23
- Amends: 0162
- Context for: MG-REQ-0111, MG-REQ-0117, #809, #810

## Context
Measured with #809 and #810 applied, `mergus-cycle` has 9,943 counted lines, 57 under the limit of
MG-REQ-0117, and two issues of 0.9 still add to it. It does two jobs: run a cycle, and decide when
one runs. The code of the second, about 1,550 lines, uses nothing of the first.

## Decision
- `mergus-schedule`, layer 5: triggers, freshness, retries and the state of the schedule. #809
  creates it.
- `mergus-cycle` keeps reading, planning, computing and previewing.
- The rollback of an environment lives in `mergus-upkeep`, next to the backup and the migration: the
  three put the state of a project back or keep it.

## Alternatives rejected
- Move `diff` and `promote` to `mergus-upkeep`: 850 lines, which are not about keeping the state.
- Raise the limit: MG-REQ-0013.

## Consequences
The two crates do not see each other; `mergus-runtime` joins them.
