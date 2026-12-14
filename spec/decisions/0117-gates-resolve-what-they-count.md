# 0117 · Gates resolve what they count: tests by exact name, checks by command, reviews by checklist

- Status: accepted
- Date: 2026-12-14
- Context for: `scripts/spec_tool.py`, `.claude/skills/review-pr`, `prepare-release`,
  `create-issues`, `spec/README.md`, #675, audit finding AUD-01 (decision 0112)

## Context
`spec_tool status` printed "by check" or "by review" for any name, and "tested" for any test
whose number prefix matched, so the Process and Traceability gates passed by construction: ten
released rules named checks that did not exist, 33 named review items no skill held, and
MG-REQ-0912 named a test that did not exist.

## Decision
- `status` resolves a test by its exact name, a check against the `xtask` commands, the CI job
  ids and the `just` recipes, and a review item against every skill's text; otherwise it shows
  `pending`, `unresolved check` or `unresolved review`.
- `check` fails on any unresolved check or review of a released phase (earlier than the
  current one). Rules of the current and later phases are reported by `status` and must be
  resolved before their release (`prepare-release`).
- Rules whose check never existed now point at the test that already verified them
  (MG-REQ-1724, 1730, 1739, 1742, 1748), at an existing check (MG-REQ-1711 `pr-format`), or at a
  review item (MG-REQ-0166 `ci-duration` at release, MG-REQ-0231 `no-ossie-parser` in reviews).
  Review items live in the skill of the session that applies them.

## Consequences
- Resolution proves that a check exists, not that it tests anything: an empty job (the
  `benchmarks` job, AUD-03) still resolves. #680 makes such checks real.
- MG-REQ-0253.4's missing pointer schema is an implementation defect, filed separately.
