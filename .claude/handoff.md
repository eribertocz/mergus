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
to let the running implementer sessions finish, launch no new ones, and stop.

- `main` at `7a6eb8d` has a stale `Cargo.lock`: `mergus-ops` is listed at 0.5.0 while the
  workspace version is 0.6.0, so every `--locked` step fails on a branch based on it, this
  hand-off included. The first implementation pull request to merge fixes it (#581, #583,
  #586 and #587 list `Cargo.lock`; their sessions were told). Merge `main` into this
  hand-off's branch after that.

- Done: #579 (ops store, journal, logs, retention; #607), #585 (withdrawn manifests; #619).
- Running implementer sessions, paused when the owner stopped work on 2026-12-11:
  - #581 (quality metrics, MG-REQ-0813/0815/0817/0818), session
    `session_01MFyANQ8kmyqDhirsE4MmYU`: work done locally, stopped because the auto-mode
    classifier denied its commit and push (comment on #581). Waits for the owner (see
    Decisions pending). It already follows #615.
  - #583 (environments, MG-REQ-1201/1202/1203/1206), session
    `session_01MFyANU2MfeoGfuHR71BQp3`: told that #618 merged; implementing MG-REQ-1203.5.
  - #586 (run report and actor, MG-REQ-1106/1108), session
    `session_01MFyANSX42HoKrG2Z9rHmfM`: told that #614 merged; its questions (#621, and the
    scope answer on #586) are answered by #623 and by the widened Files.
  - #587 (audit log, MG-REQ-1054/1055/1107), session `session_01MFyANSRLV7fVWyxoCvCAv2`:
    now depends on #586; its questions (#622) are answered by #623. Tell it to go on when #623
    and #586 merge.
- State when work stopped (2026-12-12): #624 (#581) and #625 (#583) have `Verdict: ready`
  and green `ci`; #626 (#586) is open, not yet reviewed. Every guard fails on the stale lock,
  and the owner could not use "Bypass requirements" on #624 from the phone (button disabled).
  Find a fix for `main` that does not need the owner to bypass, and do not insist on that step.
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

- #623 (spec, #621, #622): `audit verify` output, unknown host, causes of not publishing
  (decision 0098). Its guards fail only on the stale `Cargo.lock`; merge `main` into it after
  the lock is fixed, then give the link. #586 and #587 need it.
- #620 (spec): this hand-off. Same `Cargo.lock` wait.
- #621, #622 (spec-defect): answered by #623.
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

- #581: the owner was asked to choose between A (open the #581 session and write "Puedes
  seguir: guarda, sube y abre el cambio") and B (leave it stopped). No answer yet.

## Lessons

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
