# 0179 · A sheet that nothing reads is said

- Status: accepted
- Date: 2026-12-26
- Amends: 0144
- Rules: MG-REQ-0462, MG-REQ-1478

## Context
A source reads the sheet `Ventas` of each workbook of a folder. In March a person adds `Devoluciones`.
Nothing fails and nothing says that those rows are not read. The owner asked what happens when columns and
sheets are added over the months, and approved the notice on 2026-12-26.

## Decision
The load that first meets the sheet names it and says how to read it. It goes on: a sheet of notes is not an
error. The page of the connection offers to add it or to leave it.

## Alternatives
- Reading every new sheet by itself: it could be about another thing, and rows would appear that nobody chose.
- Failing: a workbook with a sheet of notes would stop the load each month.

## Consequences
The state remembers which sheets were said, so that nobody reads the same notice twice.
