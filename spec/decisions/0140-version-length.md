# 0140 · Five days of work and three of freeze

- Status: accepted
- Date: 2026-12-20
- Context for: MG-REQ-1790, MG-REQ-1793, #783.

## Context
On 2026-12-20 the maintainer gave every module of the platform one length of version: five
days of implementation, then three days of freeze in which only fixes are merged. It applies
from each module's next version, so dates already promised stay (eribertocz/mergus#783, Ornis
RDM-4.5 in eribertocz/ornis#45).

## Decision
From 0.10, a version's target date is eight days after the previous release, and its freeze
starts three days before that date. The promised dates stay: 0.8 on 2026-12-24 and 0.9 on
2027-01-20 with its freeze from 2027-01-13. 0.10 therefore ships on 2027-01-28, with its freeze
from 2027-01-25.

## Consequences
- A short version ships what is complete on its date and moves the rest to the next one
  (MG-REQ-1790), so issues are cut by area to fit one session each (MG-REQ-1705).
- The new date of each version is said on the request issue when it is planned, so the board
  stays right (MG-REQ-1754).
