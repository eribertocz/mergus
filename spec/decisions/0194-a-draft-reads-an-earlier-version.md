# 0194 · A draft reads an earlier version

- Status: accepted
- Date: 2026-12-27
- Amends: 0144
- Rules: MG-REQ-1484

## Context
Raw and gold keep versions, and the time machine only shows them. The owner asked on 2026-12-27 to use them while writing a model, and that
"Publish" be off meanwhile, with one click to go back to the latest version.

## Decision
A draft reads an earlier version, chosen above the editor or written with DuckDB's own `AT`. What is published always reads the latest. The versions
of a table are inside it and not beside it in the explorer.

## Alternatives
- To let a published model name a version: the version is deleted when its time passes, and until then the table stands still without a word.

## Consequences
"What did this give with the data of Monday?" is answered without touching anything.
