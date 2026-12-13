---
id: model-python
title: Python models written as functions (retired)
crate: mergus-project
phase: "0.4"
status: retired
depends_on: [project-layout, model-sql]
---

# Python models written as functions

Phase 0.4 shipped Python models in which every step is a function. Phase 0.9 replaces that
form with the steps of `model/steps.md` (decision 0106). The rules below are retired; the
shipped behavior and its tests stay until the rules that replace them are implemented.

### MG-REQ-0611 · Read without importing

- Status: retired
- Reason: replaced by MG-REQ-0673 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0612 · Every public function is a step

- Status: retired
- Reason: replaced by MG-REQ-0671 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0613 · The return decides the engine

- Status: retired
- Reason: replaced by MG-REQ-0673 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0614 · Parameter names wire the steps

- Status: retired
- Reason: replaced by MG-REQ-0676 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0615 · The function named like the file is the result

- Status: retired
- Reason: replaced by MG-REQ-0671 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0616 · Steps return recipes, never data

- Status: retired
- Reason: replaced by MG-REQ-0675 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0617 · Polars schema from empty frames

- Status: retired
- Reason: replaced by MG-REQ-0679 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0618 · Shared code lives in lib

- Status: retired
- Reason: a model file holds only steps (MG-REQ-0673), so it imports no `lib` module. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106

### MG-REQ-0619 · Testable as plain functions

- Status: retired
- Reason: replaced by MG-REQ-0680 in phase 0.9. Decision 0106.
- Kind: behavior
- Verify: review `retired_by_decision_0106`
- Phase: 0.4
- Decision: 0106
