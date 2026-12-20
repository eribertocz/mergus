# 0140 · A version lasts at most five days

- Status: accepted
- Date: 2026-12-20
- Context for: MG-REQ-1790, MG-REQ-1793, #783.

## Context
On 2026-12-20 the maintainer gave every module of the platform one cycle (Ornis decision 48,
eribertocz/mergus#783): a version lasts at most five days, weekends included, four of
implementation and one of freeze, and may ship earlier when every gate is green. The current
version shortens its date to fit, and the cycle is mandatory from the next one. It replaces a
request made the same day of five days of work and three of freeze.

## Decision
- A version's target date is five days after the previous release, and that day is its freeze:
  only fixes merge on it (MG-REQ-1790, MG-REQ-1793).
- 0.8 is the current version, and the owner fits it to the cycle (2026-12-20): two more days of
  implementation, 2026-12-20 and 2026-12-21, then its freeze and release on 2026-12-22. It was
  2026-12-24 with a freeze from 2026-12-22. What is not merged by the end of 2026-12-21, at
  risk #590, moves to 0.9.
- 0.9 moves from 2027-01-20 to 2026-12-27: implementation from 2026-12-23 to 2026-12-26,
  freeze and release on 2026-12-27. Its C6 items are built first, as decision 0139 says; what
  is not complete on 2026-12-27 moves to 0.10, on 2027-01-01, which still leaves Ornis 0.3.0
  its 2027-02-12. Ornis 0.1.0, which the 0.9 release workflow needs, is promised for
  2026-12-23.
- Every later version has a date too (Ornis decision 49): 0.11 on 2027-01-06, 0.12 on
  2027-01-11 and 1.0 on 2027-01-16. None waits for a neighbor version not yet released: 0.10
  and 1.0 need Menura 1.3.0 or a 1.x release, and 0.9 needs Ornis 0.1.0 (2026-12-23). When a
  date moves, the later ones move with it.

## Consequences
- The scope of a version is not cut to fit five days (owner, 2026-12-20): its work is grouped
  into few, large issues, one area each, or two small areas together (MG-REQ-1705), so that
  fewer sessions, reviews and CI runs are needed. What is still not complete on the date moves
  to the next version (MG-REQ-1790).
- The issues of a version are filed the day after the previous release, at the latest.
- Every new date is said on the request issue the same day (MG-REQ-1754).
- Two sessions at a time is the limit (MG-REQ-0136.6), and most of 0.9 lives in the same crates.
  So that both work, MG-REQ-1714 lets two issues of one crate run in parallel when they change
  different files, and treats the lists every issue only extends (the error catalog, the
  command table, the module list) like `Cargo.lock`: a conflict there is merged by keeping
  both sides. The specifier reserves the error codes of parallel issues by number. The
  specification tool's `issue` command also accepts rules of several crates, since an issue is
  cut by area (MG-REQ-1705).
- The day of freeze is not idle (owner, 2026-12-20): the next version's sessions MAY start on
  it, or as soon as every issue of the current version is closed, and their pull requests are
  merged after the tag (MG-REQ-1793). The fixes of the frozen version come first in the CI
  queue of MG-REQ-0136.7.
- Days move up (owner, 2026-12-20; Ornis RDM-4.12): five days is a maximum. A version whose
  implementation ends early freezes the next day and ships at its end; the later dates move
  earlier by the days saved, never before the day after a neighbor version they need
  (MG-REQ-1790).
