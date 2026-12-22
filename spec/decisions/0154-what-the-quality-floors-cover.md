# 0154 · What the quality floors of 0.9 cover

- Status: accepted
- Date: 2026-12-22

## Context

Issue #879 measured the checks of #803 on `main` and found six points the rules left open: which
second versions stay, which crates have a public Rust API, a benchmark of a command that does not
exist, new checks that would not block, and code of publication that is in layer 5.

## Decision

- Second versions: 14 crates that only their dependencies can remove, listed by line. The graph
  is that of the platforms shipped; 12 others are only for platforms nobody receives.
- `semver-checks` covers `mergus-adapter` and `mergus-certify`, the two crates a third party
  builds on. The generated types change with each optional field, which MG-REQ-0205 calls
  compatible, and nobody outside implements the ports.
- The four new jobs block through `ci` on Linux, so the ruleset does not change.
- Mutation covers publication where it is today, and only code that Linux compiles, because the
  full set runs there.
- Two issues that change different dependencies of one `Cargo.toml` may run in parallel.

## Rejected

- `#[non_exhaustive]` on every generated type: every place that builds one would change, for a
  promise nobody uses.
- Listing the crates of platforms not shipped: 12 more exceptions that protect nothing.
