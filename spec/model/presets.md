---
id: model-presets
title: Preset functions, the same in DuckDB and Polars
crate: mergus-project
phase: "0.12"
status: draft
depends_on: [model-reuse, model-python]
---

# Preset functions

Mergus was to ship functions to copy into a project. It does not: the code of a model uses the functions of its engine and of its libraries (decision 0201).

### MG-REQ-0690 · Preset functions are copied into the project

- Status: retired
- Reason: Pauta takes only the functions of the engine, so there are no functions of a project (decision 0201).
- Kind: behavior
- Verify: test `mg_req_0690_presets_copied_into_project`

### MG-REQ-0691 · The text of the preset functions

- Status: retired
- Reason: Pauta takes only the functions of the engine, so there are no functions of a project (decision 0201).
- Kind: behavior
- Verify: test `mg_req_0691_preset_text_exact`

### MG-REQ-0692 · The two forms of a preset agree

- Status: retired
- Reason: Pauta takes only the functions of the engine, so there are no functions of a project (decision 0201).
- Kind: behavior
- Verify: test `mg_req_0692_preset_forms_agree`
