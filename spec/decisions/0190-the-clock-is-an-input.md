# 0190 · The clock is an input

- Status: accepted
- Date: 2026-12-26
- Amends: 0189
- Rules: MG-REQ-0637, MG-REQ-0711

## Context
Mergus does not compute again a model whose data and code did not change. One that filters by the clock, "sales of today", then stays on an old day, in
silence. The owner asked on 2026-12-26 for the right solution and not a notice that the person has to understand.

Power Query and dbt have no such case because by default they compute everything again each time. SQLMesh gives the model a schedule and variables for the
dates. Mergus skips what did not change, so it has to know that the clock did.

## Decision
The clock is one more input, as a table is. Mergus finds that a model reads it, and computes it again when the day, or the moment, is another. The person
writes `current_date` or `datetime.now()` as anywhere else and learns nothing. Chance, which no input explains, gives a notice with its fix.

## Alternatives
- A notice that asks for `run_date`: it teaches the person a rule that Mergus can follow alone. The parameter stays, for a run of a past day.
- Compute everything each time: it loses what makes a run short.

## Consequences
A model that reads the moment is computed in every run, with what reads it; `every` limits that. A clock read by another library is not found: `every` and `run_date`
serve there.
