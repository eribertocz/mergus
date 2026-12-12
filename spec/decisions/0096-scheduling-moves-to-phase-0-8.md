# 0096 · Scheduling moves to phase 0.8

- Status: accepted
- Date: 2026-12-11
- Context for: phase 0.7 (`run/scheduling.md`), #589, #590, #609

## Context
`run/scheduling.md` gives one paragraph per rule. #609 lists fifteen open points: the
`[triggers]` syntax, conditions and pauses, who evaluates triggers (no command or process is
defined), how a source's new data is detected without loading it, the breach incident and
manifest mark, the publisher lock's place, expiry and heartbeat, and coalescing. Each needs a
design, and new-data detection touches every source kind.

## Decision
The whole file `run/scheduling.md` (MG-REQ-0731 to MG-REQ-0741) moves to phase 0.8, where it is
specified in full before its issues are filed. Phase 0.7 keeps `mergus run` under any external
orchestrator, as today. The reference to MG-REQ-0739 in MG-REQ-0235.2 now names phase 0.8.

## Consequences
- #589 and #590 move to milestone 0.8 and wait for that specification.
- #592 no longer depends on #590.
- MG-REQ-1108.2 (the trigger actor) comes with triggers in phase 0.8.
