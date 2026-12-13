# Specifier hand-off

Written by the `close-phase` skill at the end of phase 0.6. Read it with
`.claude/specifier.md` before anything else.

## Released

- 0.6.0, phase 0.6 (Protect), tag `v0.6.0` on `ac7ff89` (head of `release/0.6.0`), published
  as a pre-release on 2026-12-11. Release pull request #578, merged with a merge commit
  (`7a6eb8d`).
- Simulation campaign: run 48461781799 on the release branch head `ac7ff89`, all five parts
  green.

## Next phase

Phase 0.7 is under way in the same specifier session (`Current phase: 0.7`). The owner asked
to let the running implementer sessions finish, launch no new ones, and stop. Quota was
low on 2026-12-12.

- The stale `Cargo.lock` left by the 0.6.0 release merge was fixed by #624 (merged
  2026-12-12, the owner bypassed the guards from a computer).
- Done: #579 (#607), #585 (#619), #581 (#624), #583 (#625), #586 (#626), #587 (#633),
  #632 (#634, DuckLake locations for Accipiter, decision 0100), #593 (#637).
- Moved to phase 0.8: promotion, all of `environments/promotion.md` (decision 0099, #628);
  #588 is in milestone 0.8 and waits for #630 to be answered there.
- Done too: #593 (#637, which also fixed the `data_path` test fixture that broke `main`
  when #633 and #634 merged together). No implementer session is running.
- Decision 0102 (#641) moves insight (MG-REQ-1121 to 1127, spec-defect #635), MG-REQ-0183
  and MG-REQ-1307, 1314 to 1317 to phase 0.8 with #591, #592 and #594. #635 is answered in
  0.8 before #591 is launched: keep 1121 to 1123 together, fully specified (manifest
  contract change for 1121's states), and split #591 by command. Spec-defects #575 to #577
  (CI duration, missing checks) moved to milestone 0.8.
- Phase 0.7 is complete once #641 merges: next step is a release preparer session for 0.7.0
  (merge `main` into the release branch and check `cargo metadata --locked` before the link).
- Done too: #582 (#639, `run --force-schema --reason`).
- Release policy: `spec/governance/releases.md` (MG-REQ-1789 to 1799, decision 0101, #638).
  Phase 0.7's target date is 2026-12-23 (freeze 2026-12-16); it may ship earlier
  (MG-REQ-1790). Set the 0.8 target date when planning it (MG-REQ-1799).
- The owner wants the 0.7.0 tag soon; Accipiter 0.4.0 needs only #634 from it. Answer
  external specifiers (Accipiter, session `session_01MFyANRxHoPUUhgojJFBhTp`) through
  a `spec-defect` issue and a comment there, so the owner can see it.
- When planning phase 0.9, add UI rules for what `spec/ui/` lacks, aligned with Ceyx (the
  host): data visualization quality, motion (durations, reduced motion), interface writing,
  contrast per color, user research. Ask the owner for read access to the Ceyx repository.
- Implementer sessions are told in `append_system_prompt` to write no chat text and to
  message the specifier when their pull request opens and when its CI is green.

## Open items

- #621, #622 (spec-defect): answered by merged #623; close them if still open.
- #608, #609, #610, #611, #617 (spec-defect): answered by merged #612, #614, #616, #618;
  close them if they are still open.
- #504 (spec-defect): `--no-extract`. Not yet specified.
- #496 (spec-defect): maintenance (expiry, compaction, cleanup). Not yet specified.
- #575, #576 (spec-defect): pull request CI takes 13 to 28 minutes; check `ci-duration`
  is named but not implemented (MG-REQ-0166).
- #577 (spec-defect): check `no-ossie-parser` is named but not implemented (MG-REQ-0231).
- #453 (spec-defect): implementers run the whole suite locally and again in CI. Unanswered.
- #136, #140 (needs-owner): CI time limits for the bundled DuckDB build.
- #123 (needs-owner): `deny.toml` exceptions for the duckdb crate.
- #237, #71: old process issues with no label; check whether they can be closed.
- Notes with no issue yet: `mergus plan` prints no MG-REQ-0639.4 line; Python leaves
  `__pycache__` beside a `.py` model and the next run refuses it with `MG-0302`; the Windows
  ACL of MG-REQ-1053.2.

## Decisions pending

None.

## Lessons

- Before giving a release merge link, merge `main` into the release branch, regenerate
  `Cargo.lock` and check `cargo metadata --locked` on the result; a stale lock on `main`
  blocks every pull request and needs an owner bypass. The owner asked that it never
  happen again.
- The auto-mode classifier can deny an implementer's commit or push. Never route around it,
  not even by suggesting the session split the command (MG-REQ-0015): ask the owner.
- Windows fails tests that compare paths as strings or join `/`-separated paths; reviewers
  check every path comparison in tests before CI.
- A spec change an implementer needs must merge before the implementer is told to go on: an
  implementer cannot read an unmerged spec branch.
- A release is published with a prefilled link
  (`releases/new?tag=vX.Y.Z&target=release/X.Y.Z&title=vX.Y.Z`) and a short description in
  the form of the previous release, given ready to paste.
- A release branch bumps the workspace version and `Cargo.lock`; a crate added on `main` while
  the release waits keeps the old version in the lock, and the merge leaves `main` unbuildable
  with `--locked`. Merge `main` into the release branch, regenerate the lock and rerun CI
  before giving the release merge link.
