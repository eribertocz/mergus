# 0094 · PII key rotation moves to phase 0.11

- Status: accepted
- Date: 2026-12-11
- Context for: phase 0.7 (`security/pii.md` MG-REQ-1034), #584, #608

## Context
MG-REQ-1034 gives one sentence for a command that must re-extract every source with a
pseudonymized column, rebuild every gold table downstream, switch keys without leaving mixed
pseudonyms, and audit the change. Its command surface, key source, failure states, audit record
and output are undefined (#608). Raw holds only pseudonyms, so rotation is a full re-extraction:
a recovery operation that belongs with backup, restore and upgrades in phase 0.11, and that
needs the audit chain of MG-REQ-1054 (phase 0.7) to exist first.

## Decision
MG-REQ-1034 moves to phase 0.11, where it is specified with the recovery commands. Until then
`secret set pii_key` behaves as for any secret, and `mergus secret rotate` does not exist.

## Consequences
- #584 is closed as deferred.
- MG-REQ-1307 applies to `secret rotate --pii` once the command exists.
