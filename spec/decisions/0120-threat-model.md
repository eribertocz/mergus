# 0120 · A threat model in 0.9, local data at rest closed in 0.11

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-1061 to MG-REQ-1066, `security/threat-model.md`, roadmap phases 0.9
  and 0.11

## Context
The audit of 2026-12-14 (decision 0112, findings AUD-05, AUD-21 and AUD-23, issue #685)
found no threat model, and gaps against an attacker who holds the disk: the raw catalog keeps
the data keys beside the data, so attaching the file opens raw; candidates are plain Arrow
files kept across runs; the ops database keeps up to 100 failing rows per test unencrypted;
no file mode is set. The audit log is rewritten on every append with lossy decoding, waits
for its lock without limit, and its chain has no key, so anyone who can write the file can
rebuild a valid chain. The Python child has no output cap and leaves grandchildren.

## Decision
- `security/threat-model.md` holds the assets, trust boundaries and attackers, and is kept
  current by a review item (MG-REQ-1061) from 0.9, so the security work of 0.11 is measured
  against a written model.
- Phase 0.11, the hardening phase, closes the gaps: data keys wrapped by a key-encryption key
  from the secret chain (MG-REQ-1062), private local files (MG-REQ-1063), candidates and
  samples following the encryption of their zone (MG-REQ-1064), an append-only keyed audit
  log (MG-REQ-1065) and a bounded Python child (MG-REQ-1066).
- The keyed audit line adds a field; lines without it stay valid, so no audit log of an
  earlier release is broken (MG-REQ-1796).

## Consequences
Until 0.11 a holder of the disk can read raw through its catalog file; the threat model says
so in its known gaps, and the README's security section must not claim otherwise.
