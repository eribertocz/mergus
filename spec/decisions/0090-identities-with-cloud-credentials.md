# 0090 · Identities arrive with the cloud credential chain

- Status: accepted
- Date: 2026-12-10
- Context for: `security/identities.md` (MG-REQ-1011, MG-REQ-1012, MG-REQ-1014),
  `architecture/invariants.md` (MG-REQ-0141), #580, #596

## Context
Phase 0.7 listed the four identities and least privilege. The rules name the identities and
their permissions, but not how a project declares an identity, which port carries it to each
stage, how `doctor --security` reads permissions, or the codes of each failure (#596). Each
identity is a set of credentials for the catalog database and the object store. Those
credentials come from the cloud's credential chain and from OIDC (MG-REQ-1006), which is due
in phase 0.11. In the `local` profile, which phases up to 0.7 target, every identity may be
the same account (MG-REQ-1011), so the rules change nothing a local user can observe.

## Decision
MG-REQ-1011, MG-REQ-1012, MG-REQ-1014 and the invariant that depends on them, MG-REQ-0141
(INV-02), move to phase 0.11. They are specified there together with the credential chain
of MG-REQ-1006. MG-REQ-1015 stays in phase 0.7. Until 0.11, the only writer of gold remains
the publication step (MG-REQ-0502), whatever account runs it.

## Consequences
- #580 is closed as deferred. #593 keeps only MG-REQ-0148.
- `mergus promote --to prod` (`environments/promotion.md`) arrives in phase 0.7 without the
  production writer identity check. That check comes in phase 0.11.
- `roadmap.md` lists `security/identities` under phase 0.11.
