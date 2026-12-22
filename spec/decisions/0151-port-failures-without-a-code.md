# 0151 · The port failure codes are for failures that had none

- Status: accepted
- Date: 2026-12-22
- Amends: 0121

## Context

Issue #871 found that MG-REQ-0153 did not say which code wins when a rule already gives a port
failure its own code, nor which code a failure outside the six kinds gets, and that
MG-REQ-0155 did not say which schemas it covers.

## Decision

- A code that a rule already gives stays. `MG-0506`, `MG-0902` and the others say which work
  failed, which the user needs first, and scripts already depend on their exit codes. The kind
  still reaches the user through the port's message.
- The six codes replace only `MG-1304` and errors with no code. What is left on `MG-1304` is a
  failure Mergus did not foresee, which is a defect to report.
- One validator covers the root `schemas/` only. Making it cover the project and Menura schemas
  would grow a second JSON Schema engine beside the `jsonschema` crate, with no gain to a user.

## Rejected

- The kind wins everywhere: released codes and exit codes would change, and the user would lose
  which part of the work failed.
- A seventh kind "other": it says nothing to the user that `MG-1304` does not.
