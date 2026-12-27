# 0195 · The map shows the flow alone

- Status: accepted
- Date: 2026-12-27
- Amends: 0177
- Rules: MG-REQ-1448, MG-REQ-1479

## Context
The map had one column for each folder directly under `models/`, so a folder was both a way to group models and a step of the
flow. On 2026-12-27 the owner said that folders only group models and never define the flow, and that the map shows the flow alone.

## Decision
The columns of the map are Connections, Raw, Intermediate and Gold, and inside Intermediate the place of a model comes from what
it reads. The folders are seen in Models, whose groups stay as they were.

## Alternatives
- One column for each folder: moving a model to order it would move it in the flow.
- Frames or highlighting by folder on the map: models of one folder stand far apart, and Models already shows the folders.

## Consequences
The map of a project does not change when its models are moved between folders.
