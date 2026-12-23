# 0159 · A project has one run history, `dev-*` environments included

- Status: accepted
- Date: 2026-12-23
- Amends: 0157
- Context for: MG-REQ-1205, MG-REQ-0278, #804

## Context
MG-REQ-1205.1 gave a `dev-*` environment its own ops and forbade writing the project's. Two things
are called ops: the registry of loads, a catalog beside raw, and the ops tables with the journals
and the audit log (MG-REQ-0278). The review of #804 found the run writing its journal in the
project's ops directory while its freshness read the empty one of dev.

## Decision
Only the registry of loads is dev's own: it says which rows its raw holds, so both live and go
together. The run history stays in the project's ops directory, whose rows name their environment.

## Alternatives rejected
- The whole ops directory in the cache: clearing a cache would delete an audit log, and
  `mergus run status`, `mergus audit` and `mergus backup` would each need to look in many places.

## Consequences
The ops directory is local or shared and has no credentials, and one that cannot be written never
stops a run (MG-REQ-0277): a developer without access to a shared one still works.
