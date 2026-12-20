# Hand-over

Where the specifier stopped (MG-REQ-1755). Rewritten whole at each release, in at most one
page. Read it with `AGENTS.md` and `.claude/lessons.md`. Rewritten on 2026-12-20, during 0.8.

## Released

- 0.7.0 (Operate): tag `v0.7.0` on `c027948`, 2026-12-14, release pull request #642.
  Campaign run 49116332781 green.

## Next version

- 0.8 (Run unattended): every implementation issue merged by 2026-12-20, except #790 (CI
  speed, MG-REQ-0136.9), which the `ci-duration` gate needs (Linux median was 21.8 minutes).
  Then the release preparer branches `release/0.8.0`, the owner dispatches the 24-hour
  campaign, and the release is 2026-12-22 (freeze day; tag by the owner).
- 0.9: implementation 2026-12-23 to 12-26, freeze and tag 2026-12-27. Its 17 issues, #794 to
  #810, are filed by area (milestone 0.9). Order (two sessions at a time): #794 ‖ #795; #796 ‖
  #797; #798 ‖ #799; #802 ‖ #800; #803 ‖ #801; #804 ‖ #805; #806; #807. #808, #809 and #810
  are likely to move to 0.10. #794 needs Ornis 0.1.0.
- Later: 0.10 on 2027-01-01, 0.11 on 01-06, 0.12 on 01-11, 1.0 on 01-16 (decision 0140).
  When work ends early, the dates move up (MG-REQ-1790) and are said on #783.

## Neighbors (read on 2026-12-20)

- Board: https://github.com/eribertocz/ornis/issues/28. Request issue: #783.
- Menura 1.5.0 (2026-12-17); Mergus 0.8 and 0.9 pin 1.3.0.
- Ceyx 0.2.0 (2026-12-18); nothing needed before Ceyx 0.16.0 (the host, no date).
- Ornis: 0.1.0 (`ornis-delivery`) promised for 2026-12-23, needed by the 0.9 freeze (DEP-3).
  Ornis 0.3.0 needs Mergus 0.9.0 (DEP-6).

## Open items

- Spec-defects: #721 (UI tokens, decided: option 1; write the rules before the first UI
  issue of 0.10), #504 (`--no-extract`), #496 (maintenance), #453 (suite run twice), #773
  and #774 (business connectors, Excel to dashboard: not planned).
- Needs-owner: #136, #140 (CI time for bundled DuckDB), #123 (`deny.toml` for duckdb).
- Notes with no issue: `mergus plan` prints no MG-REQ-0639.4 line; `__pycache__` beside a
  `.py` model gives `MG-0302`; the Windows ACL of MG-REQ-1053.2.

## Requests

- To Ornis (#783): C6 1.0 answers applied (MG-REQ-1550.4, 1551.1, 1630.2, 1631). Every
  platform rule of 2026-12-19 and 12-20 is adopted and answered there: shared runners,
  issue sizing, five-day cycle, days move up, issues by area in `AGENTS.md`, hand-over.
- From Accipiter (0.4.0 on Mergus 0.7.0): answer through a `spec-defect` and a comment.

## Owner decisions since 0.7

- Five-day cycle, one freeze day that is the release day (decision 0140); next-version work
  may start on the freeze day and merges after the tag (MG-REQ-1793).
- Two implementer sessions at most; CI of one pull request at a time (MG-REQ-0136.6, .7).
- Scope of a version is grouped into fewer, larger issues, never cut (MG-REQ-1705).
- `.github/actions/` is an owner file like `.github/workflows/` (MG-REQ-1723).

## Decisions pending

- None.

## To verify

- The Windows Polars CPU check failure (`unknown feature flag: 'sse3'`, seen on #695, #704)
  went green on rerun; file an issue if it comes back.
- For 0.10, before its issues: UI tests with the official Playwright image, Linux only, pinned
  by digest, never the base of the distributed image (MG-REQ-1426, 1408, 1404); UI rules that
  `spec/ui/` lacks, aligned with Ceyx (visualization, motion, writing, contrast, research).
- To analyze, no version: DuckPGQ property graphs (community extension, needs a community
  trust tier and an `upgrade --check` warning).
