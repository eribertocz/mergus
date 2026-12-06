# Specifier hand-off

Written by the `close-phase` skill at the end of phase 0.5. Read it with
`.claude/specifier.md` before anything else.

## Released

- 0.5.0, phase 0.5 (Test and publish). Release pull request #462: its release commit
  `a0a8039` sits on the campaign commit `bd1a108` (#459 merged). The tag `v0.5.0` goes on
  `a0a8039`, after #462 is merged with a merge commit (not squash or rebase).
- Simulation campaign: run 47592614546 on `bd1a108`. Its result fills the Invariants line of
  #462's `## Gates` before the merge link.

## Next phase

- Phase 0.6, Protect (`spec/roadmap.md`): `security/identities.md`, `security/pii.md`,
  `security/protection.md` and the 0.6 rules of `architecture/invariants.md`,
  `contracts/menura-inputs.md`, `extract/sources.md` and `cli/commands.md`.
  `Current phase:` in `spec/roadmap.md` still says 0.5.
- Nothing of phase 0.6 is decided or started. Start with the `create-issues` skill. Review
  the phase's rules before filing issues: a rule that cannot be implemented in its phase
  becomes a `spec-defect` and a specification pull request first.
- File sources (CSV, Parquet, JSON): `kind = "files"` is declared (MG-REQ-0401,
  MG-REQ-0376.4, MG-REQ-0376.6), but no rule says how files are read and loaded. The owner
  has approved no design. Analyse it and specify it before any issue; where it belongs in
  the roadmap is to be decided.
- Menura: 1.2.0 is pinned (MG-REQ-0299). Moving the pin to Menura 1.3.0 is a specification
  change still to examine, with its effect on the schemas Mergus validates against,
  MG-REQ-0258.2 and MG-REQ-0237.
- MG-REQ-0299.4: `run` does not call the Menura version check. Examine whether that is the
  intended behaviour or a defect.

## Open items

- #461 (spec): the owner's standing directives in `.claude/specifier.md`; closes #460.
  Waits for the merge.
- #462 (release 0.5.0): waits for the simulation campaign and its merge.
- #453 (spec-defect): implementers run the whole suite locally and again in CI. Unanswered.
- #136, #140 (needs-owner): CI time limits for the bundled DuckDB build. Waiting on the owner.
- #123 (needs-owner): `deny.toml` exceptions for the duckdb crate. Waiting on the owner.
- #237 and #71: old process issues of phases 0.1 and 0.3, open with no label; check whether
  they can be closed.

## Decisions pending

- None asked of the owner.

## Lessons

- Implementer sessions ran out of disk on a full `just check` (#458, three times): a full
  test build with full debuginfo fills a cloud session's fixed disk. Fix the cause before a
  phase relies on long implementer sessions.
- A workaround accepted in one pull request (closing and reopening the gold connection in
  #455) cost a redesign (#458). Refuse workarounds at review.
- GitHub sends no event when an implementer opens a pull request: check open pull requests
  at every safety-net check.
- A merge of `main` into a branch can bring a conflict on files another merged pull request
  changed: ask the implementer to merge `main` as soon as the base moves.
- `spec/<words>` branch names take no dots, and specification commits use `docs(spec):`;
  the `scope` and `commit-format` guards reject anything else.
