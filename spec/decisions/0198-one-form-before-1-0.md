# 0198 · Before 1.0 the former form is removed

- Status: accepted
- Date: 2026-12-27
- Amends: 0101, 0119
- Rules: MG-REQ-0366, MG-REQ-0384, MG-REQ-0388, MG-REQ-0389, MG-REQ-0658, MG-REQ-0676, MG-REQ-0806, MG-REQ-1008, MG-REQ-1546, MG-REQ-1554, MG-REQ-1629, MG-REQ-1796, MG-REQ-1798

## Context
A form that was replaced had to work until 1.0, with a warning. The names of 0.11 (decision 0196) cannot live beside those of 0.10: `sales` would
be two tables. The code already reads two forms of durations, windows, periods, checks and secrets.

## Decision
The owner decided on 2026-12-27: until 1.0 there is no compatibility with a former form; it is removed and replaced. A project is converted
once, by a command or a button that shows the lines. Data and state are kept and migrated, and the contracts that
other programs read keep their versions. The forms deprecated in 0.9 are removed in 0.11 with the names.

## Alternatives
- Both forms until 1.0: two rules for the same thing, and more code and tests in each version.
- No conversion: each person would rewrite the project by hand.

## Consequences
A project of 0.10 does not run in 0.11 until it is converted, and the error says how. From 1.0 on, a replaced form works until the next major version.
