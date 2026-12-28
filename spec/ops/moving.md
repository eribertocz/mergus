---
id: ops-moving
title: A project taken to another installation
crate: mergus-upkeep
phase: "0.13"
status: draft
depends_on: [ops-recovery, ops-upgrades]
---

# Taking a project elsewhere

A person changes computer, or used Mergus alone and now installs Ornis. The project arrives whole, with
its models, its data and its history, and the Mergus it came from is not touched.

| Need | Command |
|---|---|
| Recover this installation | `mergus restore` (`ops/recovery.md`) |
| Bring a project to an empty installation | `mergus import` |

### MG-REQ-1557 · A copy in one file

`mergus backup --file <path>` MUST write one encrypted file that holds the project at one instant, as
MG-REQ-1521 takes it:

1. MG-REQ-1557.1: it holds the four parts of the project (MG-REQ-0538), also those in another place, or with `--code` only `code/`; the version of Mergus and of the state; and the SHA-256 of each part.
2. MG-REQ-1557.2: it is encrypted in the age format (age-encryption.org/v1) with a password that the person sets, asked on the terminal or
   the screen, or read from the file `--password-file` names. Mergus keeps it nowhere and says before it begins that without it nobody opens the
   copy. It is never in an argument, a log, an event or an error. A copy that stays on this computer may go without it, with `--unencrypted`.
3. MG-REQ-1557.3: it holds no secret value. It names the secrets the project uses, and carries a check
   value that tells whether another `pii_key` is the same one without revealing it.
4. MG-REQ-1557.4: with PostgreSQL the catalogs and operations are read from it at the same instant, and data in an object store is copied too. What does not
   fit on the disk is said before it begins, with its size.
5. MG-REQ-1557.5: the file is verified as MG-REQ-1523 says before it takes its name. A full disk or an
   interruption leaves no file with that name, and an existing file is never replaced.

- Kind: behavior
- Verify: test `mg_req_1557_copy_in_one_encrypted_file`
- Depends: MG-REQ-1521, MG-REQ-1523, MG-REQ-1550
- Decision: 0175

### MG-REQ-1558 · import brings a project to an empty installation

`mergus import <file> [--password-file <path>] [--dry-run] [--json]` MUST bring the project of MG-REQ-1557, or
change nothing:

1. MG-REQ-1558.1: with `--dry-run` it writes nothing outside the temporary directory, which it empties, and
   says what the file brings (models, tables, history), its version and size, the secrets that are missing,
   the settings that will not come, and every problem, all in one pass. With `--json` it is one object with
   a published schema.
2. MG-REQ-1558.2: it brings a project only to an empty one, and Mergus decides what is empty: no model, no
   source, no stored table and no manifest. Any other stops it. Two projects are never mixed.
3. MG-REQ-1558.3: it prepares everything aside and puts it in place at the end. Interrupted, the same
   command completes it, and `--undo` leaves the installation empty as it was; `--undo` is refused once the
   project was activated. The file is never changed.
4. MG-REQ-1558.4: state of any version from 0.8 is taken, one state version after another, by the
   migrations of MG-REQ-1541 and MG-REQ-1547; the limit of MG-REQ-1552 to the previous minor version is of
   `migrate` alone. A newer state stops it with `MG-1501`. The tests import each fixture of MG-REQ-1548.
5. MG-REQ-1558.5: the places and the addresses of Mergus itself (`[warehouse]`, `[files]`,
   `[cache]`, those of the environments, and where secrets are read from) stay as the installation has
   them, and those of the file are listed as not brought. The rest of `project.toml` comes from the file.
6. MG-REQ-1558.6: a source that reads a folder or a file outside the project is named, because it may not
   be on this machine. A person corrects it before the activation.
7. MG-REQ-1558.7: the audit log and the manifests come whole, their chains verified, with the names they
   had, and an entry of action `import` follows them with the SHA-256 of the file.

- Kind: behavior
- Verify: test `mg_req_1558_import_brings_a_whole_project_or_nothing`
- Depends: MG-REQ-1557, MG-REQ-0530, MG-REQ-1541, MG-REQ-1547, MG-REQ-1548, MG-REQ-1054
- Decision: 0175

### MG-REQ-1559 · What was brought waits for a person

A project that arrived by `import` MUST run nothing until a person activates it:

1. MG-REQ-1559.1: the import runs no code of the project, neither SQL of a model nor Python, connects to no
   source and starts no schedule. Until the activation, the project and its tables can be looked at, and a
   command that loads, runs a model or publishes stops and names `mergus import --activate`.
2. MG-REQ-1559.2: `mergus import --activate` is refused while a secret is missing or `pii_key` is not the
   one of the file, and says which. With another key the new pseudonyms would not match the old ones:
   going on takes `--new-pii-key`, whose message says what is lost, and is audited.
3. MG-REQ-1559.3: before it activates, it reminds the person to pause the Mergus the project came from,
   because two of them would read the same sources and publish twice. Schedules stay paused until
   `mergus schedule resume`.
4. MG-REQ-1559.4: every activation is one entry of the audit log with who and when.

- Kind: behavior
- Verify: test `mg_req_1559_brought_project_waits_for_a_person`
- Depends: MG-REQ-1558, MG-REQ-1033, MG-REQ-0750, MG-REQ-1068
- Decision: 0175

### MG-REQ-1560 · An installer brings a project by the same command

The release sheet MUST declare the review (`import --dry-run --json`) and the import as the optional
commands of the delivery contract C6 1.3, from the first version of Mergus after the release of
`ornis-delivery` that knows it. Until then the commands work the same and the sheet does not name them.
An installer passes the password as a file, never writes secrets of the project, and never looks inside it.

- Kind: process
- Verify: check `release-artifacts`
- Depends: MG-REQ-1558, MG-REQ-1629
- Decision: 0175
