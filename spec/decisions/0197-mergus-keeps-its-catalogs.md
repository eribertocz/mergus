# 0197 · Mergus keeps its catalogs

- Status: superseded by 0200
- Date: 2026-12-27
- Amends: 0042, 0091, 0120
- Rules: MG-REQ-0278, MG-REQ-0521, MG-REQ-0524, MG-REQ-0532 to MG-REQ-0537, MG-REQ-1062

## Context
A DuckDB catalog takes one program at a time, a SQLite one cannot be encrypted, and a catalog that is not encrypted shows the names and the least and greatest
values of columns whose data files are encrypted. Tried with DuckDB 2.0.1: an encrypted DuckDB catalog served with Quack takes several DuckLake clients, and
eight programs wrote 1,600 changes in one encrypted ops file with none lost.

## Decision
The owner decided on 2026-12-27: Mergus keeps encrypted DuckDB catalogs and serves them with Quack, always and unseen. SQLite goes; PostgreSQL stays for those who have it. The
client does the work and the keeper holds the lists. `ops` is called operations and is kept in the same way.

## Alternatives
- The server does the work: it cannot read a file that is on the computer of the client, PostgreSQL needs a process apart, and its clients reach more.
- To ask "only me" or "a team" when a project is made: both are the same inside.

## Consequences
DuckDB 2.0 ships Quack as stable and DuckLake 1.1 lists it as a catalog, with no warning (read on 2026-12-27). Before 0.12 is released it is tried with the tests of these rules, and the catalogs stay plain DuckDB files that open without it. Two limits that DuckLake names: `set_option` is not undone by `ROLLBACK`, and `PRAGMA database_size` gives 0, so sizes are read from the files.
