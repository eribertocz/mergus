# 0168 · What Nucifraga needs from Mergus, and in which version

- Status: accepted
- Date: 2026-12-24
- Amends: 0014, 0015 (the module they call Mimus is Nucifraga)
- Answers: #906, sixteen requests of the Nucifraga specifier, accepted with the owner's word
- Context for: MG-REQ-0191, MG-REQ-1410, MG-REQ-1423, MG-REQ-1431, MG-REQ-1440, decision 0082

## Context
Nucifraga, the optional AI module of the platform, sent sixteen requests at once in #906. Most of
them improve Mergus also without it. The owner decided on 2026-12-23 that what Mergus does today
is no reason to refuse a good proposal. Both sides agreed on the answers there; no request has to
come earlier than below. Its answers there hold the detail of each request.

## Decision
All sixteen are accepted. The session that writes the rules of a version writes those of its row,
and `create-issues` of that version puts them in its issues; no row is left out in silence.

| Version | Requests |
|---|---|
| 0.10 | REQ-1.16 the common number of a request (`traceparent`) accepted and recorded |
| 0.11 | REQ-1.8 another program let in on one computer; REQ-1.14 the files of the project read; REQ-1.4 the metrics a change affects, on the screen |
| 0.13 | REQ-1.7 a set of changes tried without touching anything; REQ-1.15 tests of a model with a small example; REQ-1.18 a failure taken away to repair it; REQ-1.12 a set of changes received as a branch, on one computer; REQ-1.4 in `review --json` |
| 1.1 | REQ-1.1 Mergus read from another machine, with REQ-1.2 the permissions of each person: no server opens without them |
| 1.2 | REQ-1.9 the proof of which installation asks a guest; REQ-1.11 run and promote from the door; REQ-1.12 on a server; REQ-1.13 signals and the opening of an address, once Ceyx publishes both |
| 1.4 | REQ-1.6 administration from the door; REQ-1.17 permissions by table and column |

REQ-1.10, the texts that spoke of this module, is done with this decision.

These rules stand in the way and change with the version that needs it: MG-REQ-1431 (one key for
one browser, 0.11), MG-REQ-1423.2 (no dashboards, 0.11), MG-REQ-0191 and decision 0082 (Git left
outside, 0.13), MG-REQ-1410.2 and MG-REQ-1440.2 (no permissions outside a host, 1.1).

What does not change: Mergus holds no AI (MG-REQ-0190), everything works without Nucifraga, and
what it proposes is reviewed by a person (MG-REQ-0191).

## Consequences
Rows 0.10 to 1.4 of the roadmap name these requests. REQ-1.6 and REQ-1.11 use the proof format
FMT-6, which Nucifraga publishes with its test kit in its version 0.5.
