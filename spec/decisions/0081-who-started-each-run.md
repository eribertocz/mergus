# 0081 · Every run names who started it

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.7 (`observability/journal.md`, MG-REQ-1108) and phase 0.9
  (`ui/integration.md`, MG-REQ-1409)

## Context
MG-REQ-0264 and MG-REQ-1107 defined the `actor` and recorded it when set, but no rule said
how it reaches Mergus, so no run carried one. The owner asked that Mergus record who ran each
thing.

## Decision
- The CLI always gives an actor: the operating system account of the process, read from the
  system so that an environment variable cannot change it. A trigger gives
  `trigger:<name>`. The UI gives the user the host signed in; an agent acting for a person
  names that person in `on_behalf_of`.
- The actor stays audit only (MG-REQ-0264): it changes no permission, plan or result.

## Consequences
- The journal, the run report and the audit chain of phase 0.7 always name who started a
  run; the UI of phase 0.9 names the signed-in user.
