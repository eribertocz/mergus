---
id: ops-upgrades
title: State migrations, upgrade checks and deprecation
crate: mergus-upkeep
phase: "0.12"
status: draft
depends_on: [ops-recovery]
---

# Upgrades

### MG-REQ-1541 · State version is separate

The state format MUST have its own version, separate from the version of Mergus:

1. MG-REQ-1541.1: the state is the manifests, the pending records, the files under
   `.mergus/` and the ops database. The state version that wrote them is carried by: a file
   `state_version` holding `{"state_version": <positive integer>}` at the catalog root and
   in `.mergus/`; the ops database's `ops.contract` (MG-REQ-1547); and a member
   `state_version` of each pending record. The ops database is versioned by the
   `mergus_ops` version in its `ops.contract` row (MG-REQ-1547). Contract documents
   (manifests, the `latest` pointer, run reports, journal lines) carry no state version:
   their `contract_version` versions them. The state version written by 0.9 is `1`;
   state written by 0.8 is version `0`;
2. MG-REQ-1541.2: a command that finds an older `state_version` file or pending record
   MUST write nothing and fail with `MG-1504`,
   exit code 1, naming both versions and the command `mergus migrate` (MG-REQ-1553);
   commands that need no state (`schema`, `validate`, `explain`, `version`, `migrate`) do
   not check it; an older ops database is migrated when opened (MG-REQ-1547.1); a root that
   holds no state gets the marker of the binary's version at its first write;
3. MG-REQ-1541.3: a binary older than the state MUST refuse to run with the error `MG-1501`,
   exit with code 1 and name both versions.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1541_state_version_checked`
- Decision: 0119

### MG-REQ-1542 · Upgrading does not recompute everything

Fingerprints MUST NOT include the Mergus version, only content and calculation rules, so
that upgrading does not rebuild unchanged models.

- Kind: behavior
- Verify: test `mg_req_1542_upgrade_keeps_fingerprints`

### MG-REQ-1543 · upgrade --check

`mergus upgrade --check` MUST run the new version on a sample and compare results with prod,
reporting how many models change.

- Kind: behavior
- Verify: test `mg_req_1543_upgrade_check_compares`

### MG-REQ-1544 · Blue/green upgrade

`mergus upgrade --env <name>` MUST build with the new version in a separate environment that
is then compared and promoted like any change; prod never stops.

- Kind: behavior
- Verify: test `mg_req_1544_blue_green_upgrade`

### MG-REQ-1545 · Pinned engines

Each Mergus version MUST pin exact DuckDB and Polars versions; changing them is a new Mergus
version with behavior-change notes. From phase 0.9 it also pins the Python and `uv` versions
of MG-REQ-0681, and each minor version pins the latest stable release of each on its freeze
date (MG-REQ-1793). From phase 0.11 it pins DuckDB alone: Python and its libraries belong to the person, and the release
declares the range of versions of Python that it was tested with (MG-REQ-0627.3).

- Kind: process
- Verify: check `pinned-engines`
- Decision: 0106, 0189

### MG-REQ-1546 · Deprecation policy

Before 1.0, a form that is replaced MUST be removed by the version that replaces it: Mergus reads and writes the new one alone (owner,
2026-12-27).

1. MG-REQ-1546.1: the former form is a validation error that names the file, the line and the new form, and
   `mergus migrate --project` rewrites it (MG-REQ-1554), so that nobody rewrites a project by hand. The code that reads the former form is
   only in what migrates.
2. MG-REQ-1546.2: nothing that a person loaded, published or wrote is lost by it: the state is migrated (MG-REQ-1552).
3. MG-REQ-1546.3: it is about the files and commands of Mergus. A contract that another program reads keeps its versions (MG-REQ-0204).
4. MG-REQ-1546.4: from 1.0 on, a form that is replaced keeps working, with a warning that names its replacement, until the next
   major version, the only one that may remove it (MG-REQ-1796).

- Kind: process
- Verify: review `deprecation-policy`
- Decision: 0198

### MG-REQ-1547 · The ops schema has ordered migrations

The ops database MUST carry its schema version in `ops.contract` (MG-REQ-0278.2):

1. MG-REQ-1547.1: each change to an ops table is a numbered migration; a binary that opens an
   ops database of an older version applies the missing migrations in order, in one
   transaction, after a copy of the file;
2. MG-REQ-1547.2: creating missing tables is not a migration: a table that exists with another
   shape is migrated or refused, never left as it is;
3. MG-REQ-1547.3: a binary that opens an ops database of a newer version writes nothing to it
   and follows MG-REQ-1541.3.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1547_ops_schema_migrates_in_order`
- Decision: 0119

### MG-REQ-1548 · Released state is read by every later version

For each released version from 0.9 on, the repository MUST keep a fixture of its state: a
small project with its manifests, a pending record, its `.mergus/` files and its ops
database, written by that version. The tests read every fixture with the current code and
run it to a publication, after the migrations of MG-REQ-1541 and MG-REQ-1547. When a phase closes,
the specifier files the issue that adds the fixture of the released version.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1548_released_state_fixtures_are_read`
- Decision: 0119

### MG-REQ-1549 · The public Rust API is checked against the last release

The public API of the crates written for third parties, `mergus-adapter` and
`mergus-certify`, MUST be compared with the last release tag in CI; a breaking change fails
unless the release is a major (MG-REQ-1796). The other crates are internal: their Rust API is
free, and the schemas they carry are checked by MG-REQ-0205.

- Kind: process
- Phase: 0.9
- Verify: check `semver-checks`
- Decision: 0119

### MG-REQ-1552 · migrate can be run again

`mergus migrate` (MG-REQ-1541.2) MUST migrate the state of the previous minor version and of
its own minor version, so that an installer can run it after each upgrade (C6 DLV-11):

1. MG-REQ-1552.1: state with no `state_version` file was written by 0.8; 0.9 migrates it
   by writing the files, the `ops.contract` row and the pending record members of
   MG-REQ-1541.1, and never rewrites a manifest (MG-REQ-0245);
2. MG-REQ-1552.2: run again after an interruption, it completes the migration; run on state
   already migrated, it changes nothing and ends with 0;
3. MG-REQ-1552.3: the fixtures of MG-REQ-1548 start with one written by 0.8.0, and the tests
   also run `migrate` twice on each fixture and compare the state.

- Kind: behavior
- Verify: test `mg_req_1552_migrate_resumes_and_is_idempotent`
- Phase: 0.9
- Depends: MG-REQ-1541, MG-REQ-1547, MG-REQ-1548
- Decision: 0138

### MG-REQ-1553 · The migrate command

`mergus migrate [--rollback] [--dry-run] [--yes] [--json]` MUST bring the state to the
binary's state version:

1. MG-REQ-1553.1: it acts on `.mergus/`, the ops database and the catalog root of every
   environment of `project.toml`; it applies the ops migrations of MG-REQ-1547.1 and writes
   the markers of MG-REQ-1541.1; with `--project` it does what MG-REQ-1554 says instead;
2. MG-REQ-1553.2: before it changes anything it copies every file it will rewrite, and the
   ops database, under `.mergus/backup/state-<from>/`, where `<from>` is the state version
   found; `--dry-run` lists the files it would change and writes nothing;
3. MG-REQ-1553.3: `--rollback` restores the newest backup, removes the files the migration
   created, and leaves the state at version `<from>`; `mergus rollback` keeps its meaning
   (MG-REQ-1226);
4. MG-REQ-1553.4: its exit codes are 0 (migrated, or nothing to migrate), 1 and 10; with
   `--json` it prints one object with `from`, `to`, `backup` (a path, or `null` when nothing
   changed) and `changed` (the paths, sorted); it emits no new `mergus_events` event.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1553_migrate_command`
- Depends: MG-REQ-1541, MG-REQ-1547
- Decision: 0119

### MG-REQ-1554 · migrate --project

`mergus migrate --project [--dry-run] [--json]` MUST rewrite the former forms of the
project's files to their replacements (MG-REQ-1546), and touch no state:

1. MG-REQ-1554.1: it rewrites every form that a rule names as rewritten by it, in the files
   where that form may appear, and keeps every other byte of each file, comments and line
   endings included. Each such rule adds its own form; the first is MG-REQ-1008.2, in
   `project.toml` and the source files;
2. MG-REQ-1554.2: it asks for no confirmation. `--dry-run` lists the files it would change and
   writes none. Run again, it changes nothing and ends with 0;
3. MG-REQ-1554.3: with `--rollback` it fails with `MG-1301`, because the project's own version
   control restores its files;
4. MG-REQ-1554.4: with `--json` it prints one object with `changed`, the paths relative to the
   project root, with `/`, sorted; with `--dry-run`, the paths it would change.
5. MG-REQ-1554.5: from phase 0.11, a project with a former form opens in the UI on one page that shows the lines that change, as they are and as
   they will be, and one button, "Convert". Before it writes, the command keeps the files it changes under
   `.mergus/backup/project-<version>/`. What it cannot rewrite it names, with the line and what to write.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_1554_migrate_project_rewrites_deprecated_forms`
- Depends: MG-REQ-1546, MG-REQ-1553
- Decision: 0119
