# Specifier hand-off

Written by the `close-phase` skill at the end of phase 0.6, updated during phase 0.7. Read it with
`.claude/specifier.md` before anything else.

## Released

- 0.6.0, phase 0.6 (Protect), tag `v0.6.0` on `ac7ff89` (head of `release/0.6.0`), published
  as a pre-release on 2026-12-11. Release pull request #578, merged with a merge commit
  (`7a6eb8d`).
- Simulation campaign: run 48461781799 on the release branch head `ac7ff89`, all five parts
  green.

## Phase 0.7: state on 2026-12-13

- Scope closed by decision 0102 (#641): every behavior rule of 0.7 is implemented and tested.
  Implemented: #579, #581, #582, #583, #585, #586, #587, #593, #632. Moved to 0.8: promotion
  (decision 0099, #588, #630) and insight, model owners and the CLI state commands
  (decision 0102, #591, #592, #594, #635). No implementer session is running.
- Release 0.7.0: pull request #642, branch `release/0.7.0`, head `c027948`, `Verdict: ready`,
  CI green. The release session is `session_01MFyANQubJDz42Vkf1EGc5p`. Changelog: manifest
  contract 1.3.0 (decision 0100, `data_path`) and the new `mergus_run_report` 1.0.0.
- Simulation campaign: run 49116332781 on `c027948`, dispatched by the owner on 2026-12-13
  13:36 UTC; it ends about 24 hours later. Sessions may not dispatch it: the owner opens the
  `simulation-campaign.yml` workflow page, "Run workflow", branch `release/X.Y.Z`.
- Next steps, in order: when the campaign is green, put its run link in the Invariants gate
  of #642's body and check that `main` has not moved (else merge `main`, regenerate the
  lock, check `cargo metadata --locked`, and a new campaign is needed, MG-REQ-0198.2); give
  the merge link (merge commit, not squash); after the merge check `main` builds with
  `--locked`; give the prefilled tag and release link for `v0.7.0` on `c027948`; run
  `close-phase`.
- The tag `v0.7.0` goes on `c027948`, the commit the campaign tested, whatever `main` holds
  later. Until #642 merges, merge no code into `main` (specification pull requests are fine):
  code on `main` would need a merge into the release branch and a new 24-hour campaign.
- Phase 0.8 is next: answer #630 (promotion) and #635 (insight; recommended: keep
  MG-REQ-1121 to 1123 together, fully specified, with a manifest contract change for
  1121's states, and split #591 by command), set the 0.8 target date (MG-REQ-1790), file
  the issues and launch implementers.
- Release policy (decision 0101, `spec/governance/releases.md`): theme first, a target date,
  only complete items, a freeze one week before, may ship earlier when complete.
- Accipiter 0.4.0 depends on Mergus 0.7.0 (manifest 1.3.0, #634). Answer external
  specifiers (Accipiter, session `session_01MFyANRxHoPUUhgojJFBhTp`) through a
  `spec-defect` issue and a comment there, so the owner can see it.
- When planning phase 0.10, add UI rules for what `spec/ui/` lacks, aligned with Ceyx (the
  host): data visualization quality, motion (durations, reduced motion), interface writing,
  contrast per color, user research. Ask the owner for read access to the Ceyx repository.
- The owner turned on "Automatically delete head branches": merged branches disappear.

## Open items

- #621, #622 (spec-defect): answered by merged #623; close them if still open.
- #608, #609, #610, #611, #617 (spec-defect): answered by merged #612, #614, #616, #618;
  close them if they are still open.
- #504 (spec-defect): `--no-extract`. Not yet specified.
- #496 (spec-defect): maintenance (expiry, compaction, cleanup). Not yet specified.
- #575, #576, #577 (spec-defect, milestone 0.8): CI takes 13 to 57 minutes; checks
  `ci-duration` and `no-ossie-parser` are named but not implemented. Known deviations of
  0.6.0 and 0.7.0.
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

- Two pull requests that each pass CI can break `main` when merged together (#633 and #634
  did). After merging pull requests in parallel, check `main` CI and fix it at once.
- Spec files have a 300-line limit (`spec lint`); the `pr-format` guard wants the exact
  headings and every rule of the issue named under "Rules covered".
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
