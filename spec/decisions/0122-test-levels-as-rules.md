# 0122 · Each test level becomes a rule with a check in 0.9

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-0105 to MG-REQ-0109, MG-REQ-0157 to MG-REQ-0159, MG-REQ-0199,
  MG-REQ-0113, MG-REQ-0181, `architecture/test-levels.md`, roadmap phase 0.9

## Context
The audit of 2026-12-14 (decision 0112, issue #680) found that the test-level table of
`architecture/testing.md` promises property tests, snapshots, SQL logic tests, mutation,
fuzzing, benchmarks with a budget and container end-to-end tests, and that none of them
exists: a table is not a rule, so no check fails. No workflow has a `schedule:`, the
`benchmarks` job exits 0 with no target, no coverage is measured, there are no doctests, and
the reproducible-build check builds twice in one path, which hides path-dependent output.

## Decision
- Every level becomes a rule with a check that measures a result: a round-trip property, a
  crash found by a fuzzer, a mutation score, a coverage figure, a benchmark time.
- One nightly workflow runs the long levels; a red nightly blocks the release.
- The reproducible build compares two builds in two directories, in CI.
- Phase 0.9, because each later phase adds code these levels must already guard.

## Consequences
The CI budget of MG-REQ-0166 holds: pull requests run only the diff's mutants, 256 property
cases and the benchmark comparison; the rest runs nightly. The mutation floor and the
coverage ratchet start from the first measured figures, recorded when the checks land.
