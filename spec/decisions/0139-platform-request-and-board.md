# 0139 · The platform request issue and the dependency board

- Status: accepted
- Date: 2026-12-19
- Rules: MG-REQ-1754, MG-REQ-1790 (dates of 0.8 and 0.9)

## Context
Ornis integrates every module of the platform. It opened one request issue in each module
(Mergus #783) and keeps a dependency board (eribertocz/ornis#28). The board shows what each
module needs from another, with a light per row, and Ornis copies it from each module's
roadmap. On 2026-12-19 Mergus's row DEP-6 was red: Ornis 0.3.0 needs Mergus 0.9.0, the first
release under C6 1.0, by about 2027-02-12, and 0.9.0 had no date.

## Decision
The owner asked for four steps at the start of every specification session (MG-REQ-1754):
1. answer the request issue;
2. act on the yellow and red rows where others wait for Mergus;
3. keep Mergus's needs in `roadmap.md` with versions and dates;
4. tell the request issue the same day a promised version or date changes.

Ornis becomes a neighbor from 0.9, because the 0.9 release workflow runs its
`ornis-delivery check` (decision 0138).

The owner moved the dates on 2026-12-19 (MG-REQ-1790):
- **0.8 ships on 2026-12-24, before Christmas, with its freeze on 2026-12-22.** This is shorter
  than the week of the release policy, by the owner's exception. The version ships with what
  is merged at the freeze, and what is not merged moves to 0.9. The rest of the scheduler,
  MG-REQ-0736 to MG-REQ-0741 (#590), starts as soon as the schedule process (#589) merges,
  and is the item most at risk.
- **0.9 ships on 2027-01-20, with its freeze on 2027-01-13.** The C6 items are filed and built
  first, so that the date rule never moves them to 0.10. This leaves Ornis 23 days before
  2027-02-12, which its board shows as green.

## Consequences
- The hand-off's "How a session starts" adds the request issue and the board.
- A change to the 0.8 or 0.9 date is said on #783 the same day.
