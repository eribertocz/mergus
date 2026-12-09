# Specifier hand-off

Written by the `close-phase` skill at the end of phase 0.5. Read it with
`.claude/specifier.md` before anything else.

## Released

- 0.5.0, phase 0.5 (Test and publish), tag `v0.5.0` on `49fc327` (head of `release/0.5.0`),
  published as a pre-release on 2026-12-08. Release pull request #462, merged with a merge
  commit (`5a8d691`). On the owner's decision it carries the 0.5 code plus the fix of #498
  and nothing else of phase 0.6.
- Simulation campaign: run 47670838596 on the release branch head `49fc327`, all five parts
  green (decision 0077: the campaign runs on the release branch head).

## Next phase

- Phase 0.6, Protect, is already under way in the same specifier session that released 0.5.0
  (`Current phase: 0.6` in `spec/roadmap.md`). Merged so far: file sources keep raw names
  (#501, MG-REQ-0455, decision 0083), column names (#528), PII on file sources (#519),
  database case clashes (#530, MG-REQ-0408), numbered model column names (#514, MG-REQ-0639).
- Left, one at a time in this order: #478 (MG-REQ-0406, MG-REQ-1031.2; its session waits for
  #541), then #479, #480, #481, #482.

## Open items

- #541 (spec): how a column that looks personal is held; closes #540. Waits for the merge;
  #478 waits for it.
- #540 (spec-defect): answered by #541.
- #504 (spec-defect): run on the raw data already loaded (`--no-extract`). Phase 0.7.
- #496 (spec-defect): maintenance (expiry, compaction, cleanup) is named but never specified.
  Phase 0.7.
- #453 (spec-defect): implementers run the whole suite locally and again in CI. Unanswered.
- #136, #140 (needs-owner): CI time limits for the bundled DuckDB build. Waiting on the owner.
- #123 (needs-owner): `deny.toml` exceptions for the duckdb crate. Waiting on the owner.
- #237 and #71: old process issues of phases 0.1 and 0.3, open with no label; check whether
  they can be closed.
- Phase 0.7 notes, no issue yet: `mergus plan` prints no MG-REQ-0639.4 line, because it
  describes no column; Python leaves `__pycache__` beside a `.py` model and the next run
  refuses it with `MG-0302`.

## Decisions pending

- None asked of the owner.

## Lessons

- MG-REQ-1733 (session-identity) counts every pull request of a session, closed ones
  included: a replacement pull request must come from a new implementer session.
- Re-running a guard job replays the event it ran on, with the old pull request body: after a
  body edit, never re-run `pr-format`; edit the body again instead.
- MG-REQ-1714: an implementer does not start while an open pull request touches its issue's
  files, unless the issue lists it under "Parallel with". Launch the next issue only after the
  overlapping pull requests merge.
- A commit subject `wip` fails `commit-format`, and history is never rewritten: the work had to
  be redone in a new pull request from a new session.
- Watch every pull request with `subscribe_pr_activity` the moment it is opened; a 30-minute
  check missed a merge by the owner.
- The simulation campaign takes about 5 hours a part, about 25 hours in all; start it as soon
  as the release head is fixed.
