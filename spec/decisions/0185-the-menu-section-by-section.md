# 0185 · The menu, section by section

- Status: accepted
- Date: 2026-12-26
- Amends: 0144, 0171, 0177
- Rules: MG-REQ-0461, MG-REQ-1421, MG-REQ-1443, MG-REQ-1444, MG-REQ-1447, MG-REQ-1448, MG-REQ-1450, MG-REQ-1459,
  MG-REQ-1462, MG-REQ-1466, MG-REQ-1473, MG-REQ-1478, MG-REQ-1479, MG-REQ-1482

## Context
With the frame built, the owner reviewed each entry of the menu on 2026-12-26: what it answers, its name, its icon
and what it repeats. They approved the eight, one by one. Two things were found missing: a way to remove what was
brought by mistake, and a limit for a workbook made to exhaust the machine.

## Decision
- **Home answers five questions**: a problem, what happens now, what ran, what waits for the person, where to begin.
  What waits is never shown as a problem.
- **Map is now Flow** (`workflow`): a street map says places, and this one says a path. It shows what a run will do
  before it runs, and which tables a failure affects.
- **Data is now Stored data**: the owner had to ask which data. Everything in Mergus is data or a table, so "Data" and
  "Tables" say nothing; what this section has is what Mergus keeps.
- **The path of a column is a short list**, not a drawing: columns over the map tangle it.
- **What is scheduled is in Runs**, where a person looks for it, and Runs takes `chart-gantt`: `play` is the icon of
  the button that runs.
- **Sources and their secrets are only in Connections.** They were in Settings too.
- **Models in no folder are "Intermediate"**: "No layer" read as a fault. "Staging" is not a default, because it is the
  name of an environment.
- **A raw table or a connection is removed** when no model reads it, and undone while raw keeps its versions.

## Alternatives
- A section for quality, schedules, alerts or costs: each has its place in the eight, and more entries confuse.
- Removing also the models that read a table: one click would undo the work of others.

## Consequences
Ceyx knows `map` and `play` as the icons of two sections, and is told of the change. #858 takes the names and icons; #859,
#860 and #861 the rest. What the owner decided for 0.11 (a model written with its name as it is, the Python engine, drafts
that bring nothing into raw) has its own pull request before the issues of 0.11.
