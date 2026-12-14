# 0113 · A replaced rule stays live until its replacement ships; deprecation lasts until a major

- Status: accepted
- Date: 2026-12-14
- Context for: `model/python.md`, `ops/upgrades.md` MG-REQ-1546, `spec/README.md`,
  `scripts/spec_tool.py`, #676, audit findings AUD-13 and AUD-14 (decision 0112)

## Context
Decision 0106 retired MG-REQ-0611 to MG-REQ-0619 in phase 0.8, although their replacements
are due in phase 0.9. Live rules still applied them "until phase 0.9" while their statements
were gone, so the behavior of phases 0.8 rested on deleted text, and their tests named rules
that no longer said anything. Separately, MG-REQ-1546 let a deprecated option be removed after
two minor versions and six months: a breaking change in a minor version, which MG-REQ-1796
forbids, while MG-REQ-1795 supports only the latest version, so the six months could not be
counted.

## Decision
- MG-REQ-0611 to MG-REQ-0619 get their statements back and the new meta line
  `- Until: 0.9 (replaced by ...)`; `spec_tool lint` accepts it only on a live rule. The
  `close-phase` session of 0.9 retires them.
- A deprecated option works with a warning until the next major version, the only one that
  may remove it; `mergus migrate --project` rewrites it.

## Consequences
- The deprecations of decisions 0109 and 0110 last until 2.0.
- MG-REQ-1628 stays retired: its phase was 0.11, so it was never due.
