# 0064 · Mergus checks the CAT-8 rules of catalog_state

- Status: accepted
- Date: 2026-12-02
- Amends: 0057 (semantic validation through Menura `validate`)
- Context for: phase 0.5 (`contracts/menura-catalog.md`, MG-REQ-0210), #380, #412

## Context
MG-REQ-0210.2 sent the semantic level (CAT-8) of both documents to Menura `validate`. But
`validate` takes the model and `catalog_schema` only (MG-REQ-0230.1). Only `compile`,
`explain` and `describe` take a `catalog_state`, and a state that breaks CAT-8 there is only a
`WCAT-03` warning: Menura ignores the state. So nothing checked the state before publication. A
published state that Menura ignores silently loses every evidence-based rewrite.

## Decision
Mergus checks the CAT-8 rules that apply to the state it writes in 0.5 (CAT-8.1, CAT-8.4,
CAT-8.6) itself, before publication (MG-REQ-0210.3). A violation is a Mergus defect with its
own MG-02xx code and exit code 10, like MG-REQ-0219.2. CAT-8.9 is kept by construction
(MG-REQ-0212, MG-REQ-0213). CAT-8.7 and CAT-8.8 wait for `aggregate_build` (phase 0.6).

## Consequences
- The schema keeps its Menura `validate` gate; the state gets a check in Mergus.
- Rejected: probing Menura `explain` with a made-up query to read `WCAT` warnings, which
  invents a query and depends on warning text; and leaving the state to Menura `load`, which
  publishes a state that is then silently ignored.
- When Menura offers a command that validates a state, MG-REQ-0210.3 can move to it by a
  specification change.
