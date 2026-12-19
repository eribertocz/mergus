# 0136 · Read the neighbors' releases

- Status: accepted
- Date: 2026-12-19
- Context for: MG-REQ-1750 to MG-REQ-1753, #775.

## Context
Mergus depends on two modules that release on their own schedule: Menura, which validates
every catalog, and Ceyx, the host of the UI. The roadmap named only Menura's version, and the
specifier read the neighbors when it remembered to. A plan could rest on a neighbor version
written from memory, or miss a release that answers a request of Mergus. Ceyx already reads
its neighbors this way (its RDM-9).

## Decision
The owner's rule of 2026-12-19:
- the neighbors are the modules of `roadmap.md` section 5, and each version's row names the
  exact version of each (MG-REQ-1750);
- the specifier reads their last release, notes and roadmap at the start of every session,
  before a plan, before a release and when a watch reports a change, and writes the reading,
  dated, in the hand-off (MG-REQ-1751);
- a plan's first line names each neighbor's version and whether it is released
  (MG-REQ-1752);
- a release that answers a request or changes a plan is told to the owner at once
  (MG-REQ-1753).

The governance range had its last ID, MG-REQ-1799, in use. The new rules take MG-REQ-1750 to
MG-REQ-1753, which no version of the repository ever held; `spec/README.md` section 5.2 now
says so.

## Consequences
- The reading lives in `.claude/handoff.md`, not in `roadmap.md`: it changes every session,
  the roadmap only when a plan changes.
- `prepare-release` checks the review item `neighbors`.
- Mergus has no automatic watch of a neighbor today; MG-REQ-1751.4 applies once one exists.
