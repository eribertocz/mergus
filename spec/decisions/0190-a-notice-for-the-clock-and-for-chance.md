# 0190 · A notice for the clock and for chance

- Status: accepted
- Date: 2026-12-26
- Amends: 0189
- Rules: MG-REQ-0637

## Context
0189 took from the detector the power to stop a model, and the reading of Python with it. The owner brought on 2026-12-26 the case of a model in Python that
filters by `datetime.now()` and takes a sample with no seed: nobody would be told before it is published. In Mergus the harm is another than the
one described there: with the same data and the same code nothing is computed again, so the table does not change each day; it stays with the last
24 hours of an old day, in silence.

## Decision
The clock and chance are found in Python too, where the imports leave no doubt of what a call is, and told with the line and the fix. They stop nothing.

## Alternatives
- Stop until the model declares it: the owner decided the opposite for SQL the same day.
- Tell also a group with no order: a table has no order, so it would be noise in almost every model.

## Consequences
Training on chance gives one notice, which `nondeterministic = ["random"]` silences.
