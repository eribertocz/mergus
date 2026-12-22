# 0145 · Scoped cargo-deny exception for humantime

- Status: accepted
- Date: 2026-12-22
- Answers: spec-defect #851 (the owner approved option 1)

## Context

MG-REQ-0105 asks for `sqllogictest`, whose version 0.29.1 needs `humantime`. `cargo deny` reports
`humantime` with the unmaintained notice RUSTSEC-2026-0542 and no safe upgrade. The crate is
reached only through a dev-dependency, so no released binary contains it.

## Decision

One exception for that advisory, written with its reason in `deny.toml` (MG-REQ-1746.5), as
decision 0028 did for `chrono`. A reader of the `.slt` format of our own was rejected: more code to
maintain for part of the format. Leaving `tests/slt/` out was rejected: MG-REQ-0105 would stay
unfulfilled.

## Consequences

#802, labelled `owner-authorized`, edits `deny.toml`. The exception is removed when `sqllogictest`
no longer pulls `humantime`.
