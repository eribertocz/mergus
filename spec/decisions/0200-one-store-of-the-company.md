# 0200 · One store of the company, and Mergus works in it

- Status: accepted
- Date: 2026-12-28
- Amends: 0041, 0042, 0046, 0091, 0120, 0170, 0187, 0189, 0192, 0196, 0199
- Supersedes: 0193, 0197
- Rules: MG-REQ-0018, MG-REQ-0006, MG-REQ-0245, MG-REQ-0387 to MG-REQ-0390, MG-REQ-0466 to MG-REQ-0468, MG-REQ-0531 to MG-REQ-0550, MG-REQ-0606, MG-REQ-0621, MG-REQ-0628, MG-REQ-0636, MG-REQ-0647 to MG-REQ-0649, MG-REQ-0688, MG-REQ-1001, MG-REQ-1007, MG-REQ-1008, MG-REQ-1062, MG-REQ-1070, MG-REQ-1129, MG-REQ-1550, MG-REQ-1557

## Context
No rule said what Mergus is for, nor whose the data is, and each part had answered for itself: a zone had a profile, raw was always encrypted, a
process of Mergus was to serve catalogs that only its key opened, a table had one name in the folder, another in the code and a third in the store, and predictions had models of
their own. On 2026-12-27 and 28 the owner went through the whole of it from nothing, in seven blocks, and approved each one.

## Decision
1. Objective: an ELT tool for people who know SQL or Python. The data and the store are the company's, and are read without Mergus.
2. Store: three DuckLake stores, raw, intermediate and gold, all in SQLite or all in PostgreSQL. Moving between them moves no data. Operations is the history of Mergus, apart.
3. Data enters by a connection, also a free one in Python, and always lands in raw. A model is SQL or Python and makes one table. SQL is held by two locks. Python is free in both, with the
   internet and the files of the person: the owner decided it on 2026-12-28, in place of a model with no internet that read no file with a table. Lineage is complete, partial or none, and is shown and never blocks.
4. A project has four parts: code, warehouse, files and mergus, which holds what is published and operations. The path of a model is the name of its table.
5. The company decides whether the data is encrypted. Mergus has no key. A secret is of one project and is never in it: the keychain holds it, or on a server a file
   that an installer gives to Mergus alone. A project from elsewhere that has Python is only looked at until a person allows it.
6. Only a person deletes a table of raw or gold. Versions expire by store: 1 year, 1 day and 90 days.
7. The base goes in 0.10, the screens in 0.11, and one version more is added before 1.0, so that a screen is built once, on what stays.

## Alternatives
- Catalogs in encrypted DuckDB files served with Quack: a process to keep alive, a key to lose, and Accipiter, Ceyx and every other reader would have to learn it. SQLite takes several programs at once, and
  Accipiter reads it since its 0.4.0.
- One store for all: one permission and one term for data as it came and for reports, because DuckLake expires a catalog as a whole (tried with DuckDB 2.0.1).
- Asking Python for its lineage, or trying it with empty tables: it says which tables were read, not what was done with them. Saying "partial" is true and simple.
- A list of what is forbidden in SQL: a new function of DuckDB would pass. A list of what is allowed refuses it.
- The base in 0.11, after the screens: each screen would be built on names, places and stores that change a week later.
- The Python of a model confined by the operating system, as in 0.9 (MG-REQ-0688): a library that was tampered with could not send the tables out. The owner prefers code
  that is free in both places, answered for by who writes it and shown by the lineage. The documentation says what it leaves open.
- Secrets encrypted by Mergus in a file of its own: the key would be on the same machine (Airflow and Metabase keep theirs in the configuration, DBeaver in its source code). The keychain already
  does it on a computer, and systemd on a server.

## Evidence (DuckDB 2.0.1, DuckLake)
- SQLite to PostgreSQL: 30 catalog tables in 0.6 s, same rows and versions, no Parquet file touched, and writing went on. The rows kept inside the catalog have to be written to files first. The
  way back, a large volume and a crash halfway are not tried: the issue tries them.
- 27 forms of query and 26 refused statements: DuckDB gives the tree of all the queries but a `PIVOT` without values. A table and a file with its name look the same in it.
- 23 ways of getting out with both locks: none did, with the catalogs in files. The issue tries them again with the catalogs in PostgreSQL and the data in an object store. The first lock alone let `getenv` pass, and the second alone the files inside the data folder and `duckdb_secrets()`.
- An Arrow table, a batch, a reader, and tables of Polars, pandas and DuckDB export Arrow. A lazy table, a list and NumPy do not.

## Consequences
- Projects of 0.9 are made again (MG-REQ-1546). Mergus has no users to lose.
- The rules that change what is written today hold `Until: 0.10`. The keeper, the profiles, the seeds, the modes `connect` and `live`, the option `raw = false` and the written models for predictions go.
- The published documents go to `mergus/published/`, apart from operations, because they are notes about tables and no tables, and because who reads gold needs them and not the history of
  Mergus. With the data in another place they go with it. The manifest gains three optional members: the state of the lineage, its cause and `updated`, false for a table whose model is gone.
- Accipiter reads SQLite today and not PostgreSQL: a company that wants both waits for it.
- Who can open a catalog can read its data. It is said where encryption is chosen.
