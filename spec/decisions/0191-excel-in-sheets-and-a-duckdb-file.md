# 0191 · Excel in sheets and a DuckDB file

- Status: accepted
- Date: 2026-12-26
- Amends: 0170
- Rules: MG-REQ-1463

## Context
The owner asked on 2026-12-26 for the published tables to be taken out as CSV, Parquet, Excel or a DuckDB database, and for a table too long for an
Excel sheet to be spread over several instead of being refused.

## Decision
The person ticks one table, several or all, in every format: a sheet each in Excel, all in one `.duckdb` file,
and a file each in CSV and Parquet, in a `.zip`. CSV offers its separator, comma by default, as the owner asked the same day. Excel splits a long table into sheets and says it before. What Excel cannot
hold in another sheet, its columns and the length of a cell, offers the other formats.

## Alternatives
- Refuse a long table, as before: the person who lives in Excel is left with nothing.

## Consequences
A total in a table of several sheets is added over them, and the page says so.
