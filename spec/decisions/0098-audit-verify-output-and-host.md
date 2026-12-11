# 0098 · Output of `audit verify` and an unknown host

- Status: accepted
- Date: 2026-12-11
- Context for: phase 0.7 (`security/protection.md` MG-REQ-1054, MG-REQ-1055), #587, #622

## Context
MG-REQ-1054.4 said `audit verify` prints one line per chain with its length, without the text
of the line or its form with `--json`. MG-REQ-1055.1 read `host` from the operating system
without saying what happens when it reports none.

## Decision
The lines are `audit: <n> entries` and `manifests <environment>: <n> manifests`, in human
output only. With `--json` no new event is added: the findings are diagnostics and
`run_finished` carries the exit code, so `mergus_events` does not change. `host` is absent
when the operating system reports no name, as `identity` is absent before phase 0.11: Mergus
never invents a value it did not read.

## Consequences
- #587 implements MG-REQ-1054.5 and the absent `host`.
- #587 depends on #586, which reads the actor of MG-REQ-1108.1.
