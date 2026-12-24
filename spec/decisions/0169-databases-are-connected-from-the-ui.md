# 0169 · A database is connected from the UI in 0.10

- Status: accepted
- Date: 2026-12-24
- Amends: 0144
- Rules: MG-REQ-1459, MG-REQ-1460

## Context
The flow of 0.10 (decision 0144) began with files only. A database needed `mergus add source`, a
file edited by hand and `mergus secret set`, so that a person without a terminal could follow its
data on the screen but never bring them. The owner found the gap on the prototype on 2026-12-24.

## Decision
"Add data" also connects a database in 0.10, with the engines that extraction reads today:
PostgreSQL and DuckDB files. The list of engines is the one the product knows, so MySQL, SQLite and
the databases read through ADBC (0.13) appear with their own phase. Listing the tables reads only
the catalog, and nothing is chosen for the person: a database holds more than what is needed. The
command line gets the same operation, because an action of the UI is one of the CLI (MG-REQ-1405).

The owner also asked that what is brought can be looked at whole: raw tables, the result of each step
and that of each model, read while scrolling, with raw never changed from the screen. MG-REQ-1408.6
said it only for the editor of 0.11; MG-REQ-1460 gives the view in 0.10, for reading.

## Consequences
MG-REQ-1460 joins #859. MG-REQ-1459 joins #861, which already holds "Add data". `mergus init --from` (MG-REQ-1303) stays in
0.13 and builds on the same reading of the catalog.
