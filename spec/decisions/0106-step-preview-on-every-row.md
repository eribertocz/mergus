# 0106 · A step preview computes every row

- Status: accepted
- Date: 2026-12-13
- Context for: phase 0.9 (`project/tools.md` MG-REQ-0378, `cli/commands.md` MG-REQ-1308)

## Context
MG-REQ-1308 refreshed the preview of `mergus dev` on a sample. A row that breaks a step, such
as the text `30/02/2026` cast to a date, can be outside the sample, so the preview would show a
step as correct when it is not. The owner asked that each step be checked on every row, as a
person expects while writing it (2026-12-13), in line with the principle that Mergus never says
it did something it did not do.

## Decision
A step preview computes the step and the steps before it over every row of their inputs, stops
at the first step that fails with the step, the error, the value and the count of rows, and
limits only the rows it shows (100). It is the same in `mergus dev`, the UI and the MCP adapter.

## Consequences
A preview of a large table takes as long as computing it; its rows stay in work. The inputs of
a `dev-*` environment are still its own (MG-REQ-1205).
