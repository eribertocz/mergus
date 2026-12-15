# 0127 · Commands that print one document with --json

- Status: accepted
- Date: 2026-12-15
- Context for: MG-REQ-0260, MG-REQ-0261, MG-REQ-1121.4, MG-REQ-1121.5, issue #661

## Context
`status`, `lineage`, `audit --at`, `diff` and `rollback` print one document with `--json`,
but MG-REQ-0260 and MG-REQ-0261 allowed only `mergus schema` to print anything but events.
Nothing said what such a command prints when it fails, and `status` had no human layout.

## Decision
- MG-REQ-0261.1 names these commands: on success, the document alone on one line; on an
  error, the events of any command, so the error code stays machine-readable. A reader tells
  them apart by the exit code, and by `contract`, which every document and event carries.
- MG-REQ-1121.5 gives the human layout of `status`.

## Consequences
No released output changes: `schema` keeps its behavior, and the other commands arrive in
phase 0.8.
