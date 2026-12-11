# 0098 · Output of `audit verify`, an unknown host and causes of not publishing

- Status: accepted
- Date: 2026-12-11
- Context for: phase 0.7 (`security/protection.md` MG-REQ-1054, MG-REQ-1055,
  `observability/journal.md` MG-REQ-1106), #586, #587, #621, #622

## Context
MG-REQ-1054.4 said `audit verify` prints one line per chain with its length, without the text
of the line or its form with `--json`. MG-REQ-1055.1 read `host` from the operating system
without saying what happens when it reports none. MG-REQ-1106.2 named no cause for a run
cancelled by the user or one with no gold, and no rule for a run with several errors.
MG-REQ-1108.1 asked for `<domain>\<user>` on Windows, which no maintained crate reads from the
process token without `unsafe` in Mergus code (MG-REQ-0009).

## Decision
The lines are `audit: <n> entries` and `manifests <environment>: <n> manifests`, in human
output only. With `--json` no new event is added: the findings are diagnostics and
`run_finished` carries the exit code, so `mergus_events` does not change. `host` is absent
when the operating system reports no name, as `identity` is absent before phase 0.11: Mergus
never invents a value it did not read. A run report's `error_code` is its first error; a run
that publishes nothing without an error says why with `cancelled`, `no_gold`, the warning code
that stopped it, or `nothing_to_publish`. On Windows the actor is always `sid:<sid>` of the
process token: it is read from the system, unique and stable, where a name is not.

## Consequences
- #586 implements the causes of MG-REQ-1106.2.
- #587 implements MG-REQ-1054.5 and the absent `host`.
- #587 depends on #586, which reads the actor of MG-REQ-1108.1.
