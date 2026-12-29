---
id: storage-catalogs
title: The store, its catalog and operations
crate: mergus-runtime
phase: "0.10"
status: draft
depends_on: [storage-zones, storage-places]
---

# The store, its catalog and operations

Rows are Parquet files. A catalog, in the DuckLake format, says which files make each table and each of its versions. There is one store, with one catalog and
one history, so that raw, intermediate and gold are always seen as they were at one same moment:

| Schema | Holds | Written |
|---|---|---|
| `raw` | The data as it arrived | By each load, one table at a time (MG-REQ-0469) |
| `intermediate` | The steps in between | By a publication, with gold (MG-REQ-0906) |
| `gold` | The tables ready to use | By a publication |
| `mergus` | The marks of loads, of stored results and of the last complete raw | With the rows that they are about |

`operations` is no store: it is the history of Mergus. It holds no table of the company, and losing it loses none.

| The company chooses | The store | operations |
|---|---|---|
| SQLite | `warehouse/catalog.sqlite` | `mergus/operations/operations.sqlite` |
| PostgreSQL | The schema `warehouse` of one database for the project | The schema `operations` of that database |

### MG-REQ-0532 · One store, in SQLite or in PostgreSQL

Raw, intermediate and gold MUST be schemas of one DuckLake store, the same on a computer and on the server of a company, and its catalog and operations MUST be both in SQLite or both in one
PostgreSQL database:

1. MG-REQ-0532.1: `[warehouse] catalog` is `"sqlite"`, the default, or a secret reference to a PostgreSQL connection. There is no other kind, and
   nothing of `[raw]`, `[gold]` or `[ops]` is left (MG-REQ-0538.5).
2. MG-REQ-0532.2: with SQLite the files are those of the table above. The folder that holds them MUST NOT be on a network file system: the
   project is refused, with the next free `MG-05xx` code and exit code 1, and the error says to keep the catalog on this computer or to use
   PostgreSQL. The data may be on the network.
3. MG-REQ-0532.3: with PostgreSQL the schemas are `warehouse` and `operations`, made by Mergus when they are missing. A database that holds another project is refused with its name (MG-REQ-0538.8).
4. MG-REQ-0532.4: several commands of Mergus, and readers outside it, use the store at once: a load does not wait for a publication, nor a reader for either. Two writers that meet are tried again by
   Mergus, up to a limit; past it the command ends with exit code 3, retryable, and nothing was written.
5. MG-REQ-0532.5: a table that Mergus did not make is never changed, expired or deleted by it, and its name is refused to a model until a person accepts to replace it (MG-REQ-0668).
6. MG-REQ-0532.6: who can open the store can read all of it, raw too. The documentation and `init` say so.

- Kind: behavior
- Verify: test `mg_req_0532_one_store_in_one_kind_of_catalog`
- Depends: MG-REQ-0538
- Decision: 0200, 0201

### MG-REQ-0533 · The keeper serves catalogs and nothing else

- Status: retired
- Reason: no process keeps the catalogs and Quack is not used (decision 0200).
- Kind: behavior
- Verify: test `mg_req_0533_keeper_gives_catalogs_only`

### MG-REQ-0534 · A catalog on disk says nothing

- Status: retired
- Reason: Mergus encrypts no catalog and has no key of its own (MG-REQ-0543, decision 0200).
- Kind: behavior
- Verify: test `mg_req_0534_catalog_file_says_nothing`

### MG-REQ-0535 · From SQLite to PostgreSQL and back

`mergus catalog move --to <postgres|sqlite> [--catalog-secret <name>] [--dry-run] [--json]` MUST take the catalog and operations from one
kind to the other without moving a data file:

1. MG-REQ-0535.1: before, it checks that it connects, that the connection is encrypted (MG-REQ-1052), that it may create what is needed and
   that the place is empty, and says what is copied. It begins when the person confirms. Meanwhile tables are read, and what writes waits.
2. MG-REQ-0535.2: it copies both, then reads both whole and compares them: every table, version and file, and the same rows for each
   table. Only when all is equal does it write the new kind in `project.toml`. Otherwise the project goes on as it was, and the error says what
   differs.
3. MG-REQ-0535.3: stopped at any point, the former ones are in use, and the same command begins again.
4. MG-REQ-0535.4: rows that DuckLake keeps inside the catalog are written to data files before the copy, because the two kinds keep them in different types.
5. MG-REQ-0535.5: the former files stay and are renamed to say so, such as `catalog.before-postgresql.sqlite`, and a former schema is renamed
   `warehouse_before_sqlite`. No command reads them, and only a person deletes them. `doctor` says that they are there and their size.
6. MG-REQ-0535.6: the data is where it was. With PostgreSQL it can be in a folder, on this computer or on the network, or in an object store.

- Kind: behavior
- Verify: test `mg_req_0535_catalogs_moved_without_moving_data`
- Depends: MG-REQ-0532, MG-REQ-0536
- Decision: 0200, 0201

### MG-REQ-0536 · Operations is the history of Mergus

What ran, when, what failed and who did it (the tables of MG-REQ-0278) MUST be kept in operations, apart from the store:

1. MG-REQ-0536.1: it is the file `mergus/operations/operations.sqlite` of the project, or the schema `operations` of its PostgreSQL. Its
   contract is `mergus_operations`, and it takes the place of `ops.duckdb`, of `[ops]` and of the directory of MG-REQ-0278.1.
2. MG-REQ-0536.2: what the rules of `observability/`, `run/` and `security/` keep in the ops directory (the journal of a run that ended, its report, the
   state of the schedule and the audit log) is kept in its tables, the audit log line by line as MG-REQ-1054 chains it. While a run lasts, its journal is a file of the work folder (MG-REQ-0540), and so are the logs of MG-REQ-1103.
3. MG-REQ-0536.3: no row of a table of the company is in it. The few rows of a failed test that MG-REQ-0815 keeps are in the work folder (MG-REQ-0540),
   until that test passes or its detail expires (MG-REQ-1104).
4. MG-REQ-0536.4: when it is lost or belongs to another state version, the store still opens, loads go on from the mark that raw holds
   (MG-REQ-0542), and only the history is empty. An
   operations of another state version is kept beside the new one as `operations.before-<version>`, so that who deleted what can still be read, and the new audit log begins
   with an entry that holds the hash of the last line of the former one.
5. MG-REQ-0536.5: several commands write it at once, and `MG-1319` ends.

- Kind: behavior
- Verify: test `mg_req_0536_operations_apart_and_expendable`
- Depends: MG-REQ-0278, MG-REQ-0532, MG-REQ-0542
- Decision: 0200, 0201

### MG-REQ-0537 · The former catalogs are removed

- Status: retired
- Reason: the catalogs of MG-REQ-0532 replace every former one, by MG-REQ-1546 (decision 0200).
- Kind: behavior
- Verify: test `mg_req_0537_former_catalogs_refused`

### MG-REQ-0541 · A store that the company already has

Who creates a project MUST be able to connect a store that exists, in SQLite or in PostgreSQL, such as that of a project whose code was lost:

1. MG-REQ-0541.1: Mergus checks that it can read and write, and shows the schemas and the tables before anything is written.
2. MG-REQ-0541.2: it keeps its encryption or its lack of it, and MG-REQ-0532.5 holds for every table that is there.
3. MG-REQ-0541.3: disconnecting it, or deleting a project, never deletes its data.

- Kind: behavior
- Verify: test `mg_req_0541_store_that_exists_connected`
- Phase: 0.13
- Depends: MG-REQ-0018, MG-REQ-0532, MG-REQ-0538
- Decision: 0200, 0201

### MG-REQ-0543 · The company decides whether the data is encrypted

`[warehouse] encrypted` MUST say whether the Parquet files of the store are encrypted, and is written when the project is made:

1. MG-REQ-0543.1: `init` and the screen propose `false` when catalogs and data are together on this computer, where the encrypted disk
   protects them, and `true` when they are in different places. The person may change it before the first load.
2. MG-REQ-0543.2: DuckLake encrypts each file with a key of its own that the catalog holds. Whoever opens the catalog reads the data, with any
   program. Mergus adds no key, and says so where it is chosen: the catalog is protected by the disk or by the users of PostgreSQL.
3. MG-REQ-0543.3: a store made with one answer and a `project.toml` that says the other is an error with the next free `MG-05xx` code and exit
   code 1. Nothing is written half one way and half the other.
4. MG-REQ-0543.4: when a disk that holds a catalog, data that is not encrypted, or `files/` is not encrypted, or Mergus cannot tell, `init`,
   `doctor` and Settings say it. It blocks nothing.
5. MG-REQ-0543.5: `files/` and operations are not encrypted by DuckLake: only the disk protects them, and the documentation says it.

- Kind: behavior
- Verify: test `mg_req_0543_company_decides_encryption`
- Depends: MG-REQ-0532, MG-REQ-0538
- Decision: 0200, 0201

### MG-REQ-0544 · Other programs read the store without Mergus

Any program that the company allows MUST read the store with DuckLake, while Mergus runs, when it is off and after it was removed:

1. MG-REQ-0544.1: a table is found by the name of its declaration, `gold.sales_by_month`. When its rows are in a physical table with another name
   (MG-REQ-1201), a view of the catalog has the name, and moves to the new version in the same transaction (MG-REQ-0906).
2. MG-REQ-0544.2: only open formats are used, and no row needs a key, a file or a program of Mergus to be read.
3. MG-REQ-0544.3: with SQLite any program of this computer opens the catalog read only while Mergus writes. From another computer people use
   Mergus in the browser, and never open that file over the network. With PostgreSQL each reader has a user of the company with its permissions.
4. MG-REQ-0544.4: `mergus catalog open` writes the lines that open the store with DuckDB and with Python, with no secret in them. The name they give the store is
   never that of one of its schemas, because its views would then be ambiguous and fail.
5. MG-REQ-0544.5: a test loads, transforms and publishes, removes Mergus and everything outside `warehouse/`, and reads every table with DuckDB
   alone, encrypted and not.

- Kind: behavior
- Verify: test `mg_req_0544_stores_read_without_mergus`
- Depends: MG-REQ-0018, MG-REQ-0532, MG-REQ-0543
- Decision: 0200, 0201
