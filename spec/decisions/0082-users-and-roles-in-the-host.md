# 0082 · Users and roles belong to the host

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.9 (`ui/integration.md`, MG-REQ-1410)

## Context
No rule said who holds users, roles and permissions (issue #522). The owner delegated the
decision.

## Decision
- Mergus keeps none. The host already signs users in (the ecosystem rule: the host owns the
  experience), so roles there serve every module at once; roles in Mergus too would be a
  second place to keep in step, a known source of drift and of holes.
- Standalone Mergus is for one person or a small trusted team: whoever signs in may do
  everything, and Mergus says so. A team that needs roles uses Mergus inside the host.
- Who did what is still recorded for everyone (MG-REQ-1108, MG-REQ-1409).

## Consequences
- No user or role store, no permission screens, in Mergus.
