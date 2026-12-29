---
id: storage-deletion
title: How long versions are kept, and who deletes what
crate: mergus-upkeep
phase: "0.10"
status: draft
depends_on: [storage-catalogs]
---

# How long versions are kept, and who deletes what

| What | Who deletes it | Earlier versions, by default |
|---|---|---|
| A table of raw | A person | 90 days |
| A table of intermediate | Mergus, when its model is gone | 90 days |
| A table of gold | A person | 90 days |
| A file of `files/` | The person | None |
| operations | Mergus, by its own terms (MG-REQ-1104) | None |

### MG-REQ-0545 · Earlier versions last 90 days

The store MUST keep its earlier versions for one term, 90 days unless the company sets another, and the version in force of every table without term:

1. MG-REQ-0545.1: `[warehouse] retention` is a duration of MG-REQ-0384.1, `"90 days"` by default, from 1 day. It is of the whole store, because DuckLake expires a catalog as a whole; no table, connection or schema has one
   of its own. It is changed in `project.toml` or in Settings.
2. MG-REQ-0545.2: any moment inside the term can be put back, compared or read. So the version that was in force when the term begins is kept too, although it is older. It is the rollback window of MG-REQ-0904.
3. MG-REQ-0545.3: a shorter term says first which versions go and how much room they free, and holds when the person confirms. When it was changed by hand in the file, maintenance expires nothing more than before until
   `mergus maintain` or Settings confirms it. A longer one holds at once, and brings nothing back.
4. MG-REQ-0545.4: `mergus storage [--json]` says the size of each schema, how much of it is earlier versions and the oldest moment that can be read.
5. MG-REQ-0545.5: besides, the version of the last complete raw (MG-REQ-0757.3) is kept whatever its age. The rows of `<table>__changes` are rows of a table in force and never expire.
6. MG-REQ-0545.6: the maintenance of MG-REQ-0549 expires them, never a load or a model.

- Kind: behavior
- Verify: test `mg_req_0545_earlier_versions_last_their_term`
- Depends: MG-REQ-0532, MG-REQ-0904
- Decision: 0200, 0201

### MG-REQ-0546 · A person deletes a table of raw or gold, or a history

A table of raw or of gold, and one with `history` of any schema (MG-REQ-0659), MUST be deleted only because a person asked, with `mergus delete <table> [--dry-run] [--json]` or its button:

1. MG-REQ-0546.1: first it says what is lost: the rows, the versions, the models that read it, the tables of gold that come from it, and, for one
   of gold, that reports outside may read it. It goes on when the person confirms; without a terminal it needs `--yes`.
2. MG-REQ-0546.2: when models of the project still name it, the first thing said is that they stop working, with their names. The person decides.
3. MG-REQ-0546.3: a deleted table can be put back with `mergus restore-table <table>`, with no `--at`, until the term of the store ends, counted from the
   deletion. Both commands say that date. A table of raw comes back in raw with its rows, and one of gold as MG-REQ-1524 publishes an earlier version.
4. MG-REQ-0546.4: taking a connection or a model out of the code, or removing a project or Mergus itself, deletes none of them. `mergus remove source`
   (MG-REQ-1482) asks for both at once, and says so.
5. MG-REQ-0546.5: the audit log says who deleted or put back what, and when.

- Kind: behavior
- Verify: test `mg_req_0546_only_a_person_deletes_a_table`
- Depends: MG-REQ-0545, MG-REQ-1055
- Decision: 0200, 0201

### MG-REQ-0547 · A table of gold whose model is gone

When a model of gold is deleted or renamed, its table MUST stay and be marked "no longer updated", with the date of its last update, until a person
deletes it (MG-REQ-0546):

1. MG-REQ-0547.1: `status`, `plan` and the screen say it. It stays in the published catalog with that mark, so that who reads it knows: the optional
   member `updated`, `false`, of its table entry in the manifest, and in the document of `status`.
2. MG-REQ-0547.2: a new model with the same `name` takes the table over: it becomes its next version.
3. MG-REQ-0547.3: a table of raw whose connection or table is no longer declared is marked the same way.

- Kind: behavior
- Verify: test `mg_req_0547_table_without_model_stays_marked`
- Depends: MG-REQ-0389, MG-REQ-0546
- Decision: 0200, 0201

### MG-REQ-0548 · A person is erased from earlier versions too

`mergus forget` (MG-REQ-1056) MUST take a person out of every version of every table of the store at once, without waiting for a term. It is the only
command that removes a version before its time, and says so before it begins: the earlier versions of the tables that held the
person can no longer be read.

- Kind: behavior
- Verify: test `mg_req_0548_forgotten_person_in_no_version`
- Phase: 1.1
- Depends: MG-REQ-0545, MG-REQ-1056
- Decision: 0200, 0201

### MG-REQ-0549 · Mergus tidies only what is its to tidy

After a run that ended well, when a day has passed since the last time, and with `mergus maintain [--dry-run] [--json]`, Mergus MUST remove what no
one can need, and nothing else:

1. MG-REQ-0549.1: versions past their term (MG-REQ-0545); tables of intermediate whose model is gone (MG-REQ-0531.4); what is in the work folder and no later run can
   use (MG-REQ-0469.4, MG-REQ-0707.2); and files of the data folders that no version of a catalog names and that are older than a day.
2. MG-REQ-0549.2: it never deletes the version in force, that of the last complete raw, a table with `history`, one that a manifest inside the window names (MG-REQ-0904), one that is being read, nor a
   file it did not write.
   It also joins the small files of a table, as `ducklake_merge_adjacent_files` does, and writes again those with many deleted rows. No version is lost by it: each one inside the term is read as before.
3. MG-REQ-0549.3: stopped at any point, the next one finishes it. A failure after a run is a warning, and never changes its result.
4. MG-REQ-0549.4: with `--dry-run` it says what would go, its size and why. What it removed is in operations.

- Kind: behavior
- Verify: test `mg_req_0549_only_expired_and_unused_removed`
- Depends: MG-REQ-0531, MG-REQ-0545, MG-REQ-0906
- Decision: 0200, 0201

### MG-REQ-0550 · An update changes no table of the company

Updating Mergus MUST change and delete no row of the store:

1. MG-REQ-0550.1: when the DuckLake of a new version needs a catalog in another format, Mergus says so and, before it converts it, keeps a copy of the catalog. It
   then checks that every table and version of before is there. When anything fails, the copy is put back and the former version goes on working.
2. MG-REQ-0550.2: the copy stays for the term of MG-REQ-0545 and is then removed.
3. MG-REQ-0550.3: only operations may begin again (MG-REQ-0536.4). It says so first, and the former file stays beside it with its version in its name.

- Kind: behavior
- Verify: test `mg_req_0550_update_keeps_every_table`
- Depends: MG-REQ-0018, MG-REQ-0536, MG-REQ-1546
- Decision: 0200, 0201

### MG-REQ-0552 · Each version of the store has a number, a date and a reason

Each change of the store is one version of DuckLake, with the number and the time that DuckLake gives it. Mergus MUST say why each one was made, and let a person name one by its number or by its date:

1. MG-REQ-0552.1: every transaction of Mergus writes with `set_commit_message` who asked for it, as the audit log names them, what it did ("load of raw.sales", "publication", "maintenance") and the id of its run. No secret and no value of a row is in it.
2. MG-REQ-0552.2: `mergus versions [<table>] [--limit <n>] [--json]` lists the versions that are kept, the newest first, 20 by default, each with its number, its time, its reason and who. With a table, only those that changed it. A version that another program
   made is listed as such.
3. MG-REQ-0552.3: `--at <version>` takes a number, a date or a time of RFC 3339. A time means the version in force then, and a date the last one of that day, in the time zone of the project. It opens the whole store as it was (`SNAPSHOT_VERSION`), so
   that no two tables are of different moments.
4. MG-REQ-0552.4: a version that is gone, or a number or a time that never had one, is an error with the next free `MG-05xx` code and exit code 1, which gives the oldest one kept and says `mergus versions`. Another version is never taken in its place.

- Kind: behavior
- Verify: test `mg_req_0552_versions_named_by_number_or_date`
- Depends: MG-REQ-0532, MG-REQ-0545
- Decision: 0201
