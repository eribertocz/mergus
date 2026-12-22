---
name: prepare-release
description: Open the release pull request of a roadmap phase when its gates pass. Use when asked to prepare a release.
---

# Prepare a release

1. Read the phase in `spec/roadmap.md` and the output of `just spec-status`.
2. Check every gate of the phase. If one fails, report which and stop. The Process and
   Traceability gates need `spec_tool status` to show no rule of the phase or earlier as
   `pending`, `unresolved check` or `unresolved review`. Also check, with evidence in the pull
   request:
   - `release-policy` (MG-REQ-1789 to MG-REQ-1799): the version's roadmap row lists exactly
     what ships, the target date and freeze held, and the notes say what was added, changed,
     fixed and deprecated, with the contract versions.
   - `neighbors` (MG-REQ-1750 to MG-REQ-1753): the version's roadmap row names the exact
     version of each neighbor, each is released, and `.claude/handoff.md` holds a reading of
     the neighbors dated on or after the day this pull request opens.
   - `readme-current` (MG-REQ-1609): the root README matches the release.
   - `ci-duration` (MG-REQ-0166): the median of the last ten pull-request CI runs on a warm
     cache is under ten minutes on each operating system (`gh api .../actions/runs`).
   - `nightly` (MG-REQ-0107): the last nightly run of `main` is green and less than a day old.
   - `flaky-quarantine` (MG-REQ-0160): every intermittent failure seen since the last release
     has its quarantine issue.
   - `watched-dependencies` (MG-REQ-0187): each watched dependency was reviewed in the quarter.
   - `setup-script`, `session-type` (MG-REQ-1725, MG-REQ-1726): `scripts/setup_repository.sh`
     matches the labels and checks in use, and `.claude/settings.json` is committed.
3. On `release/<version>`, bump the version and generate `CHANGELOG.md`. Change nothing else (MG-REQ-1739).
4. Open the pull request listing each gate and its evidence.
5. Stop. The owner merges and pushes the tag.
