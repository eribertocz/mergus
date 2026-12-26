---
id: ops-recovery
title: Recovery ladder, backups and objectives
crate: mergus-upkeep
phase: "0.12"
status: draft
depends_on: [contracts-manifest, environments-promotion]
---

# Recovery

| Problem | Remedy | Time |
|---|---|---|
| Something bad was published | `mergus rollback` | Seconds |
| One table went wrong days ago | `mergus restore-table <table> --at <time>` | Minutes |
| Catalog or storage lost or corrupted | `mergus restore --to <backup>` | By size |
| The project goes to another installation | `mergus import <file>` (`ops/moving.md`) | By size |

### MG-REQ-1521 · Consistent backup

`mergus backup` MUST pause the writer briefly, record each environment's current manifest,
back up the DuckLake catalog, reference immutable data files (incremental copy), and back up
the Mergus catalog and journal, writing a backup manifest with hashes. Catalog and data MUST
come from the same point.

- Kind: behavior
- Verify: test `mg_req_1521_backup_is_consistent`

### MG-REQ-1522 · Maintenance never races backups

Compaction, expiry and cleanup MUST NOT run during a backup and MUST NOT delete files a
valid backup needs.

- Kind: behavior
- Verify: test `mg_req_1522_maintenance_respects_backups`

### MG-REQ-1523 · Verified backups

`mergus backup verify` MUST restore into a temporary space, run `audit verify` and compare
fingerprints, and MAY be scheduled.

- Kind: behavior
- Verify: test `mg_req_1523_backup_verify_restores_and_checks`

### MG-REQ-1524 · restore-table

`mergus restore-table <table> --at <time>` MUST publish the table's version valid at that
time, within storage retention, through the normal publication sequence.

- Kind: behavior
- Verify: test `mg_req_1524_restore_table_publishes_old_version`

### MG-REQ-1525 · Objectives

With `[recovery] rpo` and `rto` set, Mergus MUST schedule backups to meet the RPO and raise
an incident when the last verified restore took longer than the RTO.

- Kind: behavior
- Verify: test `mg_req_1525_rpo_rto_enforced`

### MG-REQ-1526 · 3-2-1 and encryption

`mergus doctor` MUST check that one backup copy is off the primary site and one is immutable;
backups MUST be encrypted.

- Kind: behavior
- Verify: test `mg_req_1526_backup_policy_checked`

### MG-REQ-1527 · Runbook

`mergus backup runbook` MUST generate a step-by-step recovery guide for the specific project.

- Kind: behavior
- Verify: test `mg_req_1527_runbook_generated`

### MG-REQ-1550 · Declared state places

From phase 0.9, Mergus MUST write only in these places, each set by one key of
`project.toml`, and the release sheet MUST declare them in `state`, in this order (C6 DLV-9):

| `name` | Place | `configuration_key` | `role` | `places` |
|---|---|---|---|---|
| `project` | The project directory, `.mergus/` included | `null` (.4) | `durable` | `directory` |
| `raw` | The raw store (MG-REQ-0521) | `raw.location` | `durable` | `directory` |
| `gold` | The gold store and its catalog (MG-REQ-0245.1) | `gold.location` | `durable` | `directory` |
| `ops` | The ops directory (MG-REQ-0278.1) | `ops.location` | `durable` | `directory` |
| `cache` | The cache directory of .2 | `cache.location` | `cache` | `directory` |

1. MG-REQ-1550.1: Mergus writes nowhere else, except temporary files in the system's
   temporary directory, which it deletes itself, and the keychain that `mergus secret set`
   writes (MG-REQ-1007), which an installation by Ornis does not use;
2. MG-REQ-1550.2: `project.toml` takes the table `[cache]` with one key, `location`, a local
   directory. When it is set, it replaces `mergus/` under the user cache directory in
   MG-REQ-0194.2, MG-REQ-0195 and MG-REQ-0681.1 and .2; when it is absent, nothing changes.
   Emptying it while Mergus is stopped loses nothing: what is missing is fetched again.
   From phase 0.11 it holds no Python, and holds the copies of the drafts (MG-REQ-1483), which are fetched again too;
3. MG-REQ-1550.3: a `cloud` profile (MG-REQ-0521), and a `catalog` or `data_path` that names a
   path outside the `location` of its zone (MG-REQ-0521.2), are outside these places. They stay
   valid, and `backup verify` reports them (MG-REQ-1551.6). The sheet declares only
   `directory`, because one machine is enough (C6 DLV-9.4). `init --demo` sets neither key: its
   raw and ops zones have only a `location`, `../<name>-raw` and `../<name>-ops`, outside the
   project folder because the raw catalog holds keys (MG-REQ-0515);
4. MG-REQ-1550.4: the `configuration_key` of `project` is `null`, which C6 reads as the
   directory that holds `{configuration}` (Ornis's answer of 2026-12-20 on #783). Only that
   place has `null`, and Mergus writes nothing in it that an installer must write.

- Kind: behavior
- Verify: test `mg_req_1550_writes_only_in_declared_places`
- Phase: 0.9
- Depends: MG-REQ-0194, MG-REQ-0278, MG-REQ-0681
- Decision: 0138, 0189

### MG-REQ-1551 · Verify a stopped copy

`mergus backup verify <directory>` MUST check a copy of the `durable` places of MG-REQ-1550
made while Mergus was stopped (the backup method `stopped_copy` of C6 DLV-10), and change
nothing:

1. MG-REQ-1551.1: `<directory>` holds one directory per durable place, named as its `name` in
   MG-REQ-1550. A place whose key the copy's `project.toml` does not set is not needed; any
   other missing place is a finding;
2. MG-REQ-1551.2: it reads each place from its directory in `<directory>`, never from the
   location its key names. It opens no network connection, starts no child process, writes no
   journal, log line or ops database, and writes nothing outside the system's temporary
   directory, which it empties before it ends;
3. MG-REQ-1551.3: it reports every finding in one pass: a missing place; a `project.toml` that
   fails stage 1 (MG-REQ-1345), secret references left unresolved because a copy holds no
   secret (C6 DLV-10.4); state of a version this binary cannot read (MG-REQ-1541.3); a break in the
   audit chain or a manifest chain of any environment, checked as `audit verify` checks it
   (MG-REQ-1054.3, with its codes `MG-1015` and `MG-1016`); a table version that a current
   manifest pins and the copy cannot read (MG-REQ-0252);
4. MG-REQ-1551.4: a missing place and an unreadable table version are errors with the next two
   free `MG-15xx` codes, exit code 1, naming the place or the manifest and the table. The
   command ends with 0 when there is no finding, otherwise with the highest exit code among its
   errors. With `--json` the stream is `run_started`, a `diagnostic` per finding and
   `run_finished`;
5. MG-REQ-1551.5: from phase 0.12, a `<directory>` that holds the backup manifest of
   MG-REQ-1521 is verified as MG-REQ-1523 says instead;
6. MG-REQ-1551.6: a `catalog` or `data_path` of the copy's `project.toml` that names a path
   outside its zone's `location` is not in the copy: it is the error of a missing place, and
   names the key;
7. MG-REQ-1551.7: the DuckDB extension that reads a pinned table is loaded only from the cache
   directory (MG-REQ-0194.2, MG-REQ-1550.2), never downloaded. When it is not there, each
   pinned table is the error of an unreadable table version, whose message says that the
   extension is not in the cache.

- Kind: behavior
- Verify: test `mg_req_1551_backup_verify_checks_a_stopped_copy`
- Phase: 0.9
- Depends: MG-REQ-1550, MG-REQ-1054, MG-REQ-1541
- Decision: 0138

### MG-REQ-1555 · What expired is removed, and nothing else

`mergus maintain` MUST remove what no one can need any more, by itself after a successful `run` when a day
has passed since the last time, and when it is called:

1. MG-REQ-1555.1: it expires raw versions past their retention (MG-REQ-0516), stored tables
   (MG-REQ-0526.5), abandoned candidates, garbage of failed publications (MG-REQ-0902) and the gold
   versions, tables and documents that no manifest inside its rollback window names, in any
   environment (MG-REQ-1207);
2. MG-REQ-1555.2: it reads every environment of the store first. When one cannot be read, or belongs to a
   project it does not know, nothing that it could use is removed;
3. MG-REQ-1555.3: it never races a run, a pinned reader inside its window or a backup (MG-REQ-1522).
   Stopped at any point, the next call finishes it;
4. MG-REQ-1555.4: `--dry-run` lists what would go, with its size and reason. It is an audited action
   (MG-REQ-1055). A failure after a `run` is a warning and never changes the run's result.

- Kind: behavior
- Phase: 0.12
- Verify: test `mg_req_1555_only_expired_data_removed`
- Depends: MG-REQ-0516, MG-REQ-1207, MG-REQ-1522
- Decision: 0173

### MG-REQ-1556 · A remedy that does not exist is not offered

A message, a guide or a page MUST NOT name a command that its own version does not have. The check reads
every command named in the documentation and the message files and compares it with `mergus schema`.

- Kind: process
- Phase: 0.12
- Verify: check `docs`
- Decision: 0173
