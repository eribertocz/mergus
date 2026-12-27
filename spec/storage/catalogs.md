---
id: storage-catalogs
title: The catalogs that Mergus keeps, and PostgreSQL
crate: mergus-runtime
phase: "0.12"
status: draft
depends_on: [storage-profiles, storage-zones]
---

# The catalogs that Mergus keeps

A catalog is the list of what is stored; the data are Parquet files beside it. Mergus keeps its own, on one computer or on a server:

```
Mergus ──loads, computes, publishes──▶ encrypted Parquet files
   │
   └──Quack, this computer only──▶ the keeper ──▶ raw · intermediate · gold · operations   (encrypted DuckDB files)
```

| Catalog | For | Kept by |
|---|---|---|
| DuckDB files, served with Quack | Everybody, at first | Mergus |
| PostgreSQL | A company that already has it | The company |

A team uses one Mergus on a server and enters with the browser. Nothing is different inside: the same program, the same keeper.

### MG-REQ-0532 · Mergus keeps the catalogs of its data

The catalogs of raw, intermediate and gold MUST be DuckDB files that one process of Mergus, the keeper, opens and serves with Quack:

1. MG-REQ-0532.1: any command that needs them starts the keeper when none runs, and it ends when nobody has used it for
   a minute. Nobody starts, configures or sees it. It is the same alone and inside a host (Ornis).
2. MG-REQ-0532.2: the keeper holds the lists and does no work with the data: whoever loads, computes or publishes reads and writes the Parquet
   files itself. It stays up when that work fails.
3. MG-REQ-0532.3: its code is a module of its own, apart from the code that uses it, and both speak only through Quack, on one computer
   too. No other code of Mergus opens the files. They are ordinary DuckLake catalogs, and the keeper lets them go when it ends.
4. MG-REQ-0532.4: a batch and the row that says it was loaded are written in one transaction. After a cut, a command asks whether the
   batch is there before it writes it again, and files that no catalog names are deleted by maintenance.
5. MG-REQ-0532.5: two writers that meet on one row are tried again by Mergus, up to a limit, and the person sees nothing of it.
6. MG-REQ-0532.6: before the release, a test with 1, 10, 50 and 100 clients gives the number up to which Mergus advises these
   catalogs. The documentation says that number and how it was measured.

- Kind: behavior
- Verify: test `mg_req_0532_catalogs_kept_and_served`
- Depends: MG-REQ-0521, MG-REQ-0531
- Decision: 0197

### MG-REQ-0533 · The keeper serves catalogs and nothing else

A client of the keeper MUST NOT reach through it anything but the catalogs:

1. MG-REQ-0533.1: it listens on this computer alone, with a random token for each start that only the user who runs Mergus can read.
2. MG-REQ-0533.2: before it listens it has no access to files or network but its own files, no stored secret, and its configuration is locked: a client reads no
   file, writes none, attaches nothing and changes no setting.
3. MG-REQ-0533.3: the code of a model never reaches the keeper by itself: MG-REQ-0374 refuses its functions, and the tables of the
   catalogs themselves (`__ducklake_metadata_*`) are no name of MG-REQ-0388. Attaching raw as read-only is not taken as a protection, because a
   client with the token writes the catalog all the same.

- Kind: behavior
- Verify: test `mg_req_0533_keeper_gives_catalogs_only`
- Depends: MG-REQ-0374, MG-REQ-0532
- Decision: 0197

### MG-REQ-0534 · A catalog on disk says nothing

Unless the company decides otherwise (MG-REQ-0541.3), the files of the catalogs and of operations MUST be encrypted whole, so that whoever copies them reads no name, no value and no key:

1. MG-REQ-0534.1: each has a key of its own, made by Mergus and kept in the keychain (MG-REQ-1001), or given by the company, and never shown by a query, a log
   or an error. The company takes it whenever it wants: Settings, Storage, "Take the key", or `mergus storage key`, gives it with the lines that open the store in
   DuckDB without Mergus.
2. MG-REQ-0534.2: when the first key is made Mergus gives once a recovery code, which opens the project when the keychain is lost, and says that without
   both the data cannot be read. The copy of MG-REQ-1476 is opened by the same code.
3. MG-REQ-0534.3: no minimum or maximum is kept of a column of personal data, in any catalog.

- Kind: behavior
- Verify: test `mg_req_0534_catalog_file_says_nothing`
- Depends: MG-REQ-1001, MG-REQ-1062
- Decision: 0197

### MG-REQ-0535 · Moving to PostgreSQL and back

Creating a project MUST let the person choose who keeps the catalog (MG-REQ-0535.7). Settings, Storage (MG-REQ-0538.3), shows the state of the one in use and lets the person move it:

1. MG-REQ-0535.1: it says who keeps it ("Mergus keeps it"), whether it is well, how many tables it has, how many people use it and when the
   last copy was made. It names neither DuckDB nor Quack.
2. MG-REQ-0535.2: "Move to PostgreSQL" has three steps: connect, with the password to the keychain (MG-REQ-1009); check that it
   connects, that the connection is encrypted and that the user may create what is needed; and move. The third is not reached while a check fails.
3. MG-REQ-0535.3: only the lists are copied: the data files stay. Meanwhile nothing is published, and Mergus says so. The former
   catalog is in use until the new one was read whole and found equal, and is kept until the next copy.
4. MG-REQ-0535.4: the way back is the same. `mergus catalog move` does it in the terminal, with `--dry-run` and `--json`.
5. MG-REQ-0535.5: PostgreSQL is reached without the keeper. The names it holds are protected by its owner, not by
   MG-REQ-0534: the screen and the documentation say so, and what PostgreSQL offers for it is studied and written there when this rule is implemented.
6. MG-REQ-0535.6: Mergus advises PostgreSQL only over the number of MG-REQ-0532.6.
7. MG-REQ-0535.7: "Create a project" shows "Catalog" with two choices, "Mergus keeps it", marked at first, and "PostgreSQL", which opens the connection
   and the checks of .2 there; the project is not created while one fails. `mergus init` takes `--catalog-secret <name>` for it. With either one
   the data is kept in a folder (MG-REQ-0538) or in an object store: PostgreSQL does not need the cloud.

- Kind: behavior
- Verify: test `mg_req_0535_catalog_moved_without_moving_data`
- Depends: MG-REQ-0532, MG-REQ-1009, MG-REQ-1447
- Decision: 0197

### MG-REQ-0536 · Operations, with its whole name

The ops tables (MG-REQ-0278) MUST be called operations, and be kept by the keeper:

1. MG-REQ-0536.1: the file is `operations.duckdb`, its schema `operations`, its table in `project.toml` `[operations]` and its contract
   `mergus_operations`. It is a DuckDB file and no DuckLake: small rows that change often.
2. MG-REQ-0536.2: several commands write it at once, and `MG-1319` ends. With PostgreSQL for the catalogs it stays a file kept
   by Mergus.
3. MG-REQ-0536.3: it holds no secret. The rows of a failed test that it holds may be of persons, so it is encrypted (MG-REQ-0534).

- Kind: behavior
- Verify: test `mg_req_0536_operations_kept_and_encrypted`
- Depends: MG-REQ-0278, MG-REQ-0532
- Decision: 0197

### MG-REQ-0537 · The former catalogs are removed

Phase 0.12 MUST remove the catalogs of 0.11, and nothing brings them over (MG-REQ-1546):

1. MG-REQ-0537.1: Mergus uses no SQLite catalog. The profile `shared` and the `sqlite` extension for
   catalogs go with their code.
2. MG-REQ-0537.2: the state version changes (MG-REQ-1546.2). A DuckDB catalog of 0.11 is a store that exists, and is connected as MG-REQ-0541 says.

- Kind: behavior
- Verify: test `mg_req_0537_former_catalogs_refused`
- Depends: MG-REQ-0534, MG-REQ-0536
- Decision: 0197

### MG-REQ-0540 · Other programs read the store without Mergus

Any program that the company allows MUST read the store with DuckLake, whether Mergus runs, is stopped or was removed:

1. MG-REQ-0540.1: after each publication Mergus leaves, beside the catalog of gold, a copy of it for readers, that many programs open at once, read only. It
   needs no server and no program of Mergus, and a new copy does not disturb who has the former one open.
2. MG-REQ-0540.2: the company may ask for the same copy of raw and of intermediate. At first it is off, because raw holds data of persons.
3. MG-REQ-0540.3: the copy is encrypted when its catalog is, with a key of its own, so that who reads gold gets nothing of raw.
4. MG-REQ-0540.4: with PostgreSQL there is no copy: each reader has a user of the company with its permissions.
5. MG-REQ-0540.5: Settings, Storage, "Open in another program", gives the lines for DuckDB, Python and the tools of MG-REQ-1463. A test opens each store with
   DuckDB alone, with no file of Mergus on the machine.

- Kind: behavior
- Verify: test `mg_req_0540_store_read_without_mergus`
- Depends: MG-REQ-0018, MG-REQ-0532, MG-REQ-0534
- Decision: 0200

### MG-REQ-0541 · A store is new or one that exists

Who creates a project MUST be able to connect a store that the company already has:

1. MG-REQ-0541.1: "Create a project" offers a new store, marked at first, or "One that I have": a DuckLake catalog in a folder or in PostgreSQL, with its key when
   it has one. Mergus checks that it can read and write, and shows its schemas and tables before anything is written.
2. MG-REQ-0541.2: the tables that are there can be read by models. Mergus never changes, expires or deletes a table that it did not make, nor its files, and
   refuses a name that one of them has.
3. MG-REQ-0541.3: the company decides whether a store is encrypted. A new one is, unless the person turns it off, and one that exists stays as it
   is. When raw is not encrypted and holds columns of personal data, `doctor` and Settings say it.
4. MG-REQ-0541.4: disconnecting a store, or deleting a project, never deletes its data.

- Kind: behavior
- Verify: test `mg_req_0541_store_that_exists_connected`
- Depends: MG-REQ-0018, MG-REQ-0535, MG-REQ-0538
- Decision: 0200
