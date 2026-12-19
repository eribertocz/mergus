# 0139 · The platform request issue and the dependency board

- Status: accepted
- Date: 2026-12-19
- Rules: MG-REQ-1754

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

0.9 gets its target date, 2027-02-10 with the freeze on 2027-02-03 (MG-REQ-1790). Under that
rule the version ships on its date with what is complete. The C6 items are therefore filed
and implemented first in 0.9, so that they never move to 0.10. The date leaves Ornis two days
of margin, which its board shows as yellow.

## Consequences
- The hand-off's "How a session starts" adds the request issue and the board.
- A change to the 0.9 date is said on #783 the same day.
