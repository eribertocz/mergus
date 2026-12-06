# 0074 · Scope of phase 0.6, Menura 1.3.0, and the PII and protection details

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`security/`, MG-REQ-0237, MG-REQ-0299, MG-REQ-0406)

## Context
A review of the phase 0.6 rules before filing issues found rules that depend on later phases,
and rules that leave observable behavior open. The owner delegated every technical decision
to the specifier.

## Decision
- Identities move to 0.7 (`security/identities.md`, MG-REQ-0141, MG-REQ-0238): Mergus has no
  identities yet, no rule says how they are declared, and MG-REQ-1014 needs `promote`, which is
  0.7 with environments. The 0.7 specifier specifies their declaration first. MG-REQ-1013
  (read-only source connections) stays in 0.6.
- Rules that need a later phase move to it: MG-REQ-1055 and MG-REQ-1034 need the journal
  (0.7); MG-REQ-1312 needs MG-REQ-1404 (1.1); MG-REQ-1057 is the signed channels of 0.9.
- The pin moves to Menura 1.3.0: its integrity checks contract 1.5.0 adds `coverage_grain`
  and `base` to every `summary` check, which MG-REQ-0237.2 needs. The change is additive;
  Mergus reads both and never infers them.
- PII: one secret `pii_key` until environments; explicit normalization forms; HMAC computed
  by Mergus, never in the source; a flagged column without decision is held on the first
  extraction too; column lineage from DuckDB's parse of the select expressions, everything
  inherits when the parse cannot resolve a column or the model is Python.
- TLS: `verify-full` for PostgreSQL, weaker only for loopback or a Unix socket; no `tls` key.
  rustls applies only to connections Mergus opens itself.
- Gold encryption is `[gold] encrypted`; spill and temporary files live in one private
  directory per run, removed at its end.
- MG-REQ-0406 gives the `[pii]` lines to add instead of a command: classifying is editing the
  source file, so no new command is added.

## Consequences
- Phase 0.6 is files, PII, protection and summaries. Phase 0.7 grows by identities and audit.
- Moving the pin needs an owner-authorized change of `.github/workflows/ci.yml` (the install
  tag of MG-REQ-0299.3).
