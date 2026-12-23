# 0160 · SQL that Mergus does not write enters by one function

- Status: accepted
- Date: 2026-12-23
- Amends: 0121
- Context for: MG-REQ-0151, #808

## Context
MG-REQ-0151 let a statement be made only of constant text, quoted parts and what DuckDB returns.
The SQL of the project (its models, macros and `expr` tests) and the queries of Menura are none
of these, and running them is what Mergus does. The implementer of #808 asked how they enter.

## Decision
The same one function of the port wraps every text Mergus does not write. The check `typed-sql`
lists the places that may call it, so a new one is seen in a review.

## Alternatives rejected
- One function for each origin: four names for one act, and nothing more is checked.
- A free function without a list: any text could enter, which is what the rule prevents.
