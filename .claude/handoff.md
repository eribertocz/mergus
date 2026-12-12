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
- Done: #579 (#607), #585 (#619), #581 (#624), #583 (#625).
- Running implementer sessions:
  - #586 (run report and actor, MG-REQ-1106/1108), session
    `session_01MFyANSX42HoKrG2Z9rHmfM`, PR #626. Code reviewed at 022fe94 with no blocking
    finding; asked to fix the 400-line limit, drop the undefined Windows `sid:unknown`
    (it now returns a port error), and merge `main` after #625. When CI is green, post the
    verdict (only the delta since 022fe94 needs a look), give the link, archive the session.
  - #587 (audit log, MG-REQ-1054/1055/1107), session `session_01MFyANSRLV7fVWyxoCvCAv2`:
    has not started coding; waits for #586. #623 merged. The owner chose to leave it for
    later because of quota: tell it to go on when #626 merges and the owner says so.
- Not launched yet, in this order: #582 (MG-REQ-0233; depends on #579 and #586), #588
  (promotion), #591 (insight), #592 (CLI), #593 (MG-REQ-0148), #594 (MG-REQ-0183).
- #588 needs its promotion details checked against what moved to 0.8 before launch
  (MG-REQ-1228 moved to 0.8 by decision 0093).
- Phase 0.8 (milestone 4) holds scheduling (#589, #590; run/scheduling.md) and the rest of
  environments (MG-REQ-1204, 1205, 1207, 1208, 1228, mixed manifests of #618). Both must be
  fully specified before 0.8 issues are launched.
- Phase 0.11: identities (MG-REQ-1108.2 triggers), PII key rotation (MG-REQ-1034, #612),
  MG-REQ-0238.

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
