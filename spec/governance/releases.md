---
id: governance-releases
title: Release policy
crate: none
phase: "0.7"
status: draft
depends_on: [governance-workflow]
---

# Release policy

How versions are planned, frozen, tagged and announced. The release pull request and the
tag are in `workflow.md` (MG-REQ-1715) and `guards.md` (MG-REQ-1739).

### MG-REQ-1789 · Theme first

Each minor version (X.Y.0) MUST have one theme, planned in `roadmap.md` before work starts:
a coherent set of features that a user adopts together.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1790 · Target date

Each minor version MUST have a target date in `roadmap.md`. On that date the version ships
with what is complete, and any unfinished item moves to the next version. The date moves
only for a defect that would make the release unsafe. When everything planned for the
version is complete and tested before the date, the version MAY ship early.

A version lasts at most five days, weekends included: four days of implementation from the day
after the previous release, then one day of freeze (MG-REQ-1793), which is its target date
(platform rule, owner 2026-12-20, Ornis decisions 48 and 49). Every version of the roadmap has
a target date, five days after the one before it and at least one day after the neighbor
versions it needs. When a date moves, the later dates move with it, and the new dates are said
on the request issue the same day (MG-REQ-1754).

Five days is a maximum, and days saved are not lost (platform rule, owner 2026-12-20, Ornis
RDM-4.12). When a version's implementation ends before its fourth day, its day of freeze is the
next day and it ships at the end of that day. The next version starts the day after. The target
dates of the later versions move earlier by the days saved, but never before the day after a
neighbor version they need. The new dates are said on the request issue the same day.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101, 0140

### MG-REQ-1791 · Release only complete items

An item MUST ship only when it is merged, tested and documented. A single feature never
justifies a release by itself.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1792 · Accumulate on main

Between releases, finished work MUST stay on `main` unreleased. Unfinished items are never
shipped half-done.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1793 · Freeze

On the target date, the version's day of freeze, only fixes MAY be merged: no new feature,
contract field or rule.

Work on the next version MAY start on the day of freeze, or earlier when the version's issues
are all closed: its implementer sessions count towards the limit of MG-REQ-0136.6, its issues
are filed in the next version's milestone, and its pull requests are merged only after the
version's tag is pushed. The frozen version's fixes come first in the CI queue of
MG-REQ-0136.7.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101, 0140

### MG-REQ-1794 · Patches are for fixes only

A patch version (X.Y.Z) MUST only correct a bug, a security issue, or an engine or
dependency pin that another project needs. It never adds a feature, a contract field or a
rule. It is tagged from `main` when `main` holds no unreleased feature; otherwise the fix
ships in the next minor version.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1795 · No maintenance branches

Only the latest version MUST be supported. A fix that cannot wait for the target date is
shipped by tagging the next minor version early from `main`, which only ever holds complete
items (MG-REQ-1791, MG-REQ-1792).

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1796 · Major versions break contracts

After 1.0, a major version (X.0.0) MUST be the only place for breaking changes, announced in
`roadmap.md` at least one minor version ahead, with the replaced behavior deprecated in the
meantime. Until 1.0, and in it, each version replaces and removes (MG-REQ-1546), and its notes say what changes, what to write instead and
whether a table is loaded again beside the former one.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101, 0198

### MG-REQ-1797 · Cross-project needs

A request from another project MUST go into the next planned release of its kind (patch or
minor), not into a release of its own, unless it blocks that project's production use.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1798 · Release notes

Every release MUST publish notes written for its users: what was added, changed, fixed and
deprecated or removed, with the contract versions it produces and accepts.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

### MG-REQ-1799 · Plan, then tag

Before tagging, the `roadmap.md` row of the version MUST list exactly what shipped; anything
moved out is listed in a later row, never dropped.

- Kind: process
- Verify: review `release-policy`
- Decision: 0101

## Neighbors

### MG-REQ-1750 · Neighbors and their versions

The neighbors of Mergus MUST be the modules it depends on directly, as `roadmap.md` section 5
names them. The row of each version in `roadmap.md` MUST name the exact version of each
neighbor that version needs, and the version is built and released against those versions.

- Kind: process
- Verify: review `neighbors`
- Phase: 0.8
- Decision: 0136

### MG-REQ-1751 · Read the neighbors

The specifier MUST read the last release, the release notes and the roadmap of every
neighbor at these moments:

1. MG-REQ-1751.1: at the start of every specification session, before any other work;
2. MG-REQ-1751.2: before the plan of a version is presented to the owner;
3. MG-REQ-1751.3: before a version is released;
4. MG-REQ-1751.4: when an automatic watch of a neighbor reports a change.

Each reading is written in `.claude/handoff.md` with its date: the last release of each
neighbor and what the next version of Mergus needs from it. A neighbor's version is taken
from its published release, never from memory.

- Kind: process
- Verify: review `neighbors`
- Phase: 0.8
- Decision: 0136

### MG-REQ-1752 · The plan names the neighbors

The first line of the plan of every version MUST name, for each neighbor, the version it
needs and whether that version is released on the day the plan is presented, as read by
MG-REQ-1751.2 (for example: "needs Menura 1.3.0, released; Ceyx 0.16.0, not released").

- Kind: process
- Verify: review `neighbors`
- Phase: 0.8
- Decision: 0136

### MG-REQ-1753 · Tell the owner at once

When a neighbor's release answers something Mergus asked for, or changes what a planned
version needs, the specifier MUST tell the owner at once, with its effect on the plan and a
recommendation.

- Kind: process
- Verify: review `neighbors`
- Phase: 0.8
- Decision: 0136

### MG-REQ-1754 · The platform request and the dependency board

Ornis, the platform's integrator, keeps one request issue per module and a dependency board
that it copies from each module's roadmap. Mergus's request issue is eribertocz/mergus#783 and
the board is eribertocz/ornis#28. At the start of every specification session, after the
reading of MG-REQ-1751.1, the specifier MUST:

1. MG-REQ-1754.1: read every comment of the request issue and answer there;
2. MG-REQ-1754.2: read the board and act on every yellow or red row where Mergus is the module
   others wait for: give the version and date it needs, or say on the request issue why it
   cannot, and tell the owner (MG-REQ-1753);
3. MG-REQ-1754.3: keep in `roadmap.md` what Mergus needs from other modules, each with its
   version and the date it is needed by, because Ornis copies the board from there;
4. MG-REQ-1754.4: when a version or a date Mergus promised changes, say so on the request
   issue the same day.

- Kind: process
- Verify: review `neighbors`
- Phase: 0.8
- Decision: 0139

### MG-REQ-1755 · The version hand-over

When a version is released, its specifier MUST, before leaving (platform rule, maintainer
2026-12-20, Ornis FLU-14):

1. MG-REQ-1755.1: leave the next version ready: its rules written and its issues filed by area,
   medium or large, every file checked (MG-REQ-1705), so it has few pull requests and few CI
   waits;
2. MG-REQ-1755.2: rewrite `.claude/handoff.md` completely, in at most one page: what was
   released, with its tag and date; the next version with its dates of implementation, freeze
   and tag, and its issues in order; the neighbors read that day and the link of the dependency
   board (MG-REQ-1754); open items; requests to other modules and their answers; the
   maintainer's decisions since the last hand-over; decisions pending; points to verify;
3. MG-REQ-1755.3: add to `.claude/lessons.md`, one rule per lesson and never rewriting it
   whole: what made the work faster, every mistake with how to avoid it, how to work with
   implementer sessions and with the owner, the economy of tokens, and what is particular to
   this repository;
4. MG-REQ-1755.4: close everything: no session working, no pull request open without a written
   reason, no scheduled task left.

The hand-over lives only in `.claude/handoff.md` and the recipe only in `.claude/lessons.md`.
The next specifier reads `AGENTS.md`, the hand-over and the recipe, reviews the version already
specified, fixes its gaps and starts; it never redoes what is done.

- Kind: process
- Verify: review `release-policy`
- Phase: 0.8
- Decision: 0139
