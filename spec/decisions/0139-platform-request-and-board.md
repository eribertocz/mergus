# 0139 · The platform request issue and the dependency board

- Status: accepted
- Date: 2026-12-19
- Rules: MG-REQ-1754, MG-REQ-0136, MG-REQ-0166, MG-REQ-1790 (dates of 0.8 and 0.9)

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

Ornis also recommended three changes to CI (2026-12-19), because the platform shares about 20
hosted runners, of which 5 run macOS, and jobs waited more than 20 minutes. The owner accepted
two of them as MG-REQ-0136:
- superseded runs are cancelled;
- `spec/` branches skip the build and the tests.

The third, Linux alone on pull requests, is rejected. It would merge code never checked on
macOS and Windows (MG-REQ-0189), and Windows has caught real faults. Instead, macOS and Windows
run the checks as one job each, and only Linux splits them into parallel parts. MG-REQ-0166
therefore keeps its ten minutes on Linux and allows forty on macOS and Windows.

The platform then made shared runners a rule, DEP-4 (eribertocz/ornis#35), proposed by Ceyx.
Mergus adds two items of it: one push per round of work, and cleaning the queue. Mergus has no
scheduled workflow, so the staggered nightly hours of DEP-4.3 do not apply to it.

The maintainer then asked every module for one workflow run at a time per repository until the
queue is empty, suggesting one `concurrency` group for the whole repository. Mergus keeps the
limit by hand instead (MG-REQ-0136.7): GitHub keeps only the newest waiting run of a group and
cancels the others, so a push to one pull request would cancel the waiting required checks of
every other one. MG-REQ-0136.8 gives any future scheduled workflow an hour of its own.

On 2026-12-20 the maintainer gave the platform a rule on issue size (eribertocz/ornis#41,
Ornis FLU-4.3 and FLU-4.4): issues are cut by area of work, neither tiny nor huge, and their
"Files" are checked before filing. MG-REQ-1705 now says so in place of "one to eight rules of
one crate": that count split one area across sessions and CI runs. The open 0.8 issues were
grouped by it: #660 (dev environments are not scheduled) joins #590, the rest of the scheduler.

Review of #788 (2026-12-20): `status`, `validate` and the scheduler must read `.py` models to
follow freshness lineage, and the project's Python may be missing. Failing with `MG-0629`
(exit 1) would stop `status`, which must work when the project is broken, and an untyped note
would break MG-REQ-1324. MG-REQ-0731.5 makes it the warning `MG-0719`: the tables behind a
`.py` model are not judged, and the command goes on.

The same review raised where a failure of the finalizer's last steps goes. MG-REQ-1102.6 keeps
the lease until the journal is loaded, so no other run starts meanwhile, and the event stream
must end with `run_finished` (MG-REQ-0260). A failure to remove the lease, the scratch
directory or the run lock therefore cannot be an event or a journal line: MG-REQ-0709.2 prints
it for a person on standard error. Nothing is blocked: a lease not renewed dies after 90 seconds,
a lock file that can be taken belongs to no live command, and a scratch directory left behind
only takes space; the warning names it.

## Consequences
- The hand-off's "How a session starts" adds the request issue and the board.
- A change to the 0.8 or 0.9 date is said on #783 the same day.
- The version hand-over (maintainer, 2026-12-20, Ornis FLU-14) is MG-REQ-1755. The playbook
  `.claude/specifier.md` and the `Lessons` section of the hand-off move into
  `.claude/lessons.md`, which grows; the hand-off is rewritten whole at each release. The
  playbook's rule that the specifier of a phase files nothing for the next one is replaced:
  the next version is left ready.
