---
id: storage-places
title: The four parts of a project and where each one is
crate: mergus-project
phase: "0.10"
status: draft
depends_on: [project-layout]
---

# The four parts of a project

```text
<project>/
  code/                          what people write; the only part in Git
    project.toml
    sources/<connection>.toml    or <connection>.py
    sources/<table>.model.yaml   what Mergus says of a loaded table that a model reads
    models/                      in the folders the person wants
      <table>.model.yaml         which table comes out (model/pauta.md)
      <table>.sql or .py         with what calculation
  warehouse/                     the tables of the company
    catalog.sqlite
    data/                        Parquet, in one folder for each schema
      raw/
      intermediate/
      gold/
  files/                         what is no table: a trained model, a PDF, an image; optional
  mergus/                        what is of Mergus and nobody else changes
    published/                   which version of each table of gold is in use, in JSON (contracts/manifest.md)
    operations/
      operations.sqlite          the history of Mergus
```

With PostgreSQL, `warehouse/catalog.sqlite` and `mergus/operations/` do not exist: they are inside the database.

### MG-REQ-0538 · A project has four parts

A project MUST be one folder with `code`, `warehouse`, `files` and `mergus`, as above:

1. MG-REQ-0538.1: only `code` goes to Git. Mergus makes the repository's `.gitignore` for none of the others, because they are outside `code`.
2. MG-REQ-0538.2: what is optional is not there until it is used: `files/` and the folders of the data.
3. MG-REQ-0538.3: `mergus` runs from the folder of the project, from `code/` or from any folder inside them. Paths in messages are relative to the
   folder of the project, and with it in another one `--project <folder>` names it.
4. MG-REQ-0538.4: the warehouse, its data and `files` may each be in another place. A place is refused, with what to do, when Mergus cannot
   write there, when another project uses it or when it is inside `code/`. `mergus/published/` is
   where who reads gold finds it: when `data` names another place `published/` is in it, beside `gold/`, and otherwise in `mergus/`.
5. MG-REQ-0538.5: `project.toml` says it, and holds only what differs from the default. A relative path starts at the folder of the project:

   ```toml
   [warehouse]
   location = "warehouse"            # the default
   catalog = "sqlite"                # or { secret = "warehouse" }, a PostgreSQL connection
   data = "s3://company/sales"       # a folder or an object store; the default is warehouse/data
   encrypted = true
   retention = "90 days"             # the default (MG-REQ-0545)

   [files]
   location = "/mnt/shared/sales-files"
   ```

   `data` is required with PostgreSQL: the company always says where its data is.
6. MG-REQ-0538.6: `mergus init` asks for the name, the kind of catalog with the place of the data, and whether the data is encrypted (MG-REQ-0543.1), each with
   its default proposed, and writes the rest. `--catalog-secret <name>`, `--data <place>`, `--files <folder>` and `--encrypted <true|false>` answer it.
7. MG-REQ-0538.7: an installation that sets the places (MG-REQ-1550.4) sets the same keys, and
   `[mergus] location`, which only an installer needs. `mergus config` says who set each.
8. MG-REQ-0538.8: a place outside the folder of the project, and a store in PostgreSQL, keep the `name` of the project that uses them: in the table `mergus.project` of the store, or in the file `mergus-project.json` of the place. Another
   name is refused with both, and with the way on: to put the former one back. A place inside the folder is of that project, whatever its name.

- Kind: behavior
- Verify: test `mg_req_0538_project_has_four_parts`
- Decision: 0200, 0201

### MG-REQ-0539 · The data moves to another place

`mergus storage move --data <place> [--dry-run] [--json]` MUST take the data of the store to another place, whole or not at all:

1. MG-REQ-0539.1: before, it says how much is copied and the free space. It copies, checks that each file is equal, and only then writes the
   new place in the catalog and in `project.toml`. Interrupted, the former place is in use and the same command goes on.
2. MG-REQ-0539.2: it ends with a publication that computes nothing and names the new place (MG-REQ-0530.2), so that readers follow it.
3. MG-REQ-0539.3: the former files stay until the person deletes them.
4. MG-REQ-0539.4: who moved the folder by hand says it with `--found`: nothing is copied, and Mergus checks that the files are there
   (MG-REQ-0530.3). The error of a store that is not found offers it.

- Kind: behavior
- Verify: test `mg_req_0539_data_moved_whole_or_not_at_all`
- Phase: 0.13
- Depends: MG-REQ-0530, MG-REQ-0538
- Decision: 0199, 0200, 0201

### MG-REQ-0540 · Work is not part of the project

What Mergus needs only while it works MUST be in the cache folder of the user, `mergus/work/<h>/`, where `<h>` names the
project, and never in the project:

1. MG-REQ-0540.1: the cache folder is `mergus/` in the user cache directory of the system, or `[cache] location` (MG-REQ-1550.2). The work folder is what former rules put in `.mergus/`: scratch, candidates, plans, locks, the journal of the run under way and the copies
   of files a program was given. `.mergus/` is no more.
2. MG-REQ-0540.2: deleting it while Mergus is stopped loses no table and no history: at most the next run computes again what it would have
   reused.
3. MG-REQ-0540.3: only the running user can read it (MG-REQ-1063). It is not in a backup.
4. MG-REQ-0540.4: two computers that work on one project take the lock of a run where both see it, in its PostgreSQL; the lease of a publication (MG-REQ-0734) stays beside
   the pointer. A project in SQLite is worked on
   from one computer.

- Kind: behavior
- Verify: test `mg_req_0540_work_outside_the_project`
- Depends: MG-REQ-0503, MG-REQ-0538
- Decision: 0200, 0201

### MG-REQ-0551 · The data in an object store

`[warehouse] data` MAY be `s3://<bucket>/<prefix>`, in any service that speaks S3 (Amazon S3, Cloudflare R2, MinIO, Google Cloud Storage with its S3 keys), and everything works as in a folder:

1. MG-REQ-0551.1: `data_secret = { secret = "<name>" }` gives its credentials: a text of pairs `key_id=… secret=… region=… endpoint=…`, the last two optional. It is resolved as any other secret (MG-REQ-1001) and given to DuckDB in
   a secret of the session, for that prefix alone. It is in no file, message or manifest. Without it the project is refused, with the text that is missing.
2. MG-REQ-0551.2: the catalog is in SQLite or in PostgreSQL. Operations and the catalog are never in the object store.
3. MG-REQ-0551.3: `published/` is beside the data (MG-REQ-0538.4), and the pointer moves with a conditional write. A service that has none is refused at the first use, before anything is written, because two runs could
   undo each other.
4. MG-REQ-0551.4: a cut of the network is tried again as DuckDB does, and then ends the run with exit code 3, retryable, and nothing published. What was left without a table is tidied by MG-REQ-0549.
5. MG-REQ-0551.5: any other address, such as `gs://` or `az://`, is a validation error that says which ones are taken.
6. MG-REQ-0551.6: it is tried in CI against a server that runs on the machine, with a load, a run, a cut in the middle, an expiry and a reader without Mergus (MG-REQ-0544).

- Kind: behavior
- Verify: test `mg_req_0551_data_in_an_object_store`
- Depends: MG-REQ-0538, MG-REQ-0549, MG-REQ-0906, MG-REQ-1001
- Decision: 0201
