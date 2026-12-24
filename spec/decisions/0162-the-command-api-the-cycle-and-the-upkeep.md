# 0162 · The command API, the run cycle and the upkeep are three crates

- Status: accepted
- Date: 2026-12-23
- Amends: 0111
- Context for: MG-REQ-0116, MG-REQ-0117, #809, #810

## Context
Decision 0111 moved the logic of `mergus-cli` into `mergus-runtime`. Measured on the code of 0.9:
after `mergus-load` and `mergus-publish` leave, `mergus-runtime` keeps about 6,400 counted lines, and
about 13,000 of the 14,800 of `mergus-cli` go down. Together they are twice the limit of
MG-REQ-0117, and they are three jobs: say what each command does, run a cycle, and keep the state.

## Decision
- `mergus-cycle`, layer 5: read, plan, compute and preview the models, and their schedule. It is what
  is left of the old `mergus-runtime`, with the execution code that is now in the CLI.
- `mergus-upkeep`, layer 5: backup, its check, and the migration of the state.
- `mergus-runtime`, layer 6: the command API and nothing else. The edges go to layer 7.
- #809 renames what is left of `mergus-runtime` to `mergus-cycle`; #810 creates `mergus-runtime` anew
  as the command API, and `mergus-upkeep`.

## Alternatives rejected
- One module `command` inside the old crate: 19,000 lines, over the limit from the first day.
- A crate for each command: many small crates with the same shared base under all of them.

## Consequences
An edge still sees one crate. A command that needs the cycle and the upkeep joins them in the API,
because crates of one layer do not see each other.
