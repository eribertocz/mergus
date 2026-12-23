# 0164 · A run publishes what it found computed

- Status: accepted
- Date: 2026-12-23
- Context for: MG-REQ-0712, 0803, 1122

## Context
A run that fails keeps the results it computed, and the next one skips those models. Three rules only
spoke of computed models: gold could keep the old rows of a skipped model, its lineage stayed under a
run that published nothing, and the load a first run made itself was not found, because it ended after
the run started. A test that names another model did not say when it runs outside gold.

## Decision
- A skipped model is published when gold does not hold its result. Computing it again would repeat
  finished work.
- The run that publishes writes the lineage, also of the unpublished models read. The alternative,
  looking for the newest run that computed the model, gives the wrong lineage when a failed run had
  other code.
- A test that names a model that reads the tested one waits for it. Refusing it would forbid a common
  check, the key of a source against a dimension built from it.
