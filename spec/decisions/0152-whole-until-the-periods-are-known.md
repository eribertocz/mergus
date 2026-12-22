# 0152 · A model is computed whole until its periods are known

- Status: accepted
- Date: 2026-12-22
- Amends: 0148

## Context

Issue #874 found that no engine reads `step.periods`: every incremental model is computed whole,
and its rows are right. Only the plan and the run report name periods, and `mergus` never gave
the affected ones, so the plan could say "nothing is recomputed" of a table that was. MG-REQ-0652
also left open which periods change when the input is a model, which run counts as the last one,
and what "every period" is when its limits are not known.

## Decision

- In 0.9 a run computes such a model whole and the plan says so. Rows that are right and a plan
  that tells the truth come before speed.
- Computing only the periods is work of phase 0.10 (MG-REQ-0652.4 and .5), in its own issue.
- What counts is the loads since the result being replaced, not the last run: a run that stops
  after its extraction must not hide its rows (MG-REQ-0143).
- "Every period" is said by leaving `periods` out, which needs no limits.

## Rejected

- Following the column by its name alone: a model that changes the value under the same name
  would leave old rows published.
- A fixed range that holds every date: a false list of periods in the plan and the report.
