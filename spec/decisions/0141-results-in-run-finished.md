# 0141 · A command's result travels in run_finished

- Status: accepted
- Date: 2026-12-22
- Context for: MG-REQ-0265, #796, #799, #801, #806.

## Context
`ls`, `explain`, `doctor` and `plan` print their result only for a person. With `--json` it went
to standard error as text, which MG-REQ-1128 forbids from 0.9, so a program would lose it. The
rules of `python`, `preview` and `ls --parameters`, all of 0.9, say that they emit their content
as events, but no event of `mergus_events` can hold it.

## Decision
`run_finished` gains one optional member, `result`, typed for each command. It is a minor
version of the contract, 1.1.0.

## Alternatives
- A new event type: a new `enum` value is a major version (MG-REQ-0204), and every reader of
  `mergus_events` 1 would have to change.
- One document per command (MG-REQ-0261.1): it would replace the events that `ls`, `explain`,
  `doctor` and `plan` print since they exist, and break who reads their `run_finished`.

## Consequences
- The whole schema of `result` arrives with the first issue that needs it, #799, so that the
  later ones only fill their member and no two of them raise the version.
- A preview's rows travel in one line; `--limit`, 100 by default, bounds it.
