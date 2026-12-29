---
id: storage-profiles
title: Storage profiles and guarantee levels
crate: mergus-runtime
phase: "0.3"
status: draft
depends_on: [storage-zones, contracts-adapter]
---

# Profiles

Until phase 0.10 a zone has a profile. From then on there are no profiles: `[warehouse]` says it once for the store (MG-REQ-0538).

| `profile` | For | Gold is |
|---|---|---|
| `local` | Development on one machine | DuckLake in a folder |
| `shared` | Several processes on one machine | DuckLake with a SQLite catalog |
| `cloud` | Production | DuckLake with a PostgreSQL catalog on S3, GCS or Azure |
| `server` | A DuckLake catalog served over Quack, reached as a client, from phase 0.7 (decision 0036) | DuckLake (level A); a DuckDB file through the server is level C+, phase 1.2 |

| Guarantee | Means | When |
|---|---|---|
| Verified | Pinned versions, rollback, audit per version, summaries | `copy` or `connect` over a versioned format |
| Correct | Always correct, no rollback or per-version audit | `copy` over an unversioned store |
| Live | Correct and current, no summaries | `live` mode |

### MG-REQ-0521 · Profiles are complete defaults

Each profile except `server`, which comes in phase 0.7, MUST configure catalog, data
location and concurrency of a zone (`[raw]`, `[gold]`, `[ops]`) from its `location` alone, as
DuckLake attach strings:

| `profile` | Catalog | Data files | Clients |
|---|---|---|---|
| `local` | DuckDB file `<location>/catalog.ducklake` (`ducklake:<file>`) | `<location>/data/` | one process |
| `shared` | SQLite file `<location>/catalog.sqlite` (`ducklake:sqlite:<file>`) | `<location>/data/` | several local processes |
| `cloud` | PostgreSQL, from the secret reference `catalog` (`ducklake:postgres:<value>`) | `<location>`, an object-store URL | several, remote |

1. MG-REQ-0521.1: `local` and `shared` need only `location`, a local directory; `cloud` needs
   `location` and `catalog`, the one credential it cannot default;
2. MG-REQ-0521.2: advanced users MAY override `catalog` (a path for `local` and `shared`, a
   secret reference for `cloud`) and `data_path`; any other key is an error (MG-REQ-0361);
3. MG-REQ-0521.3: the `sqlite` extension is installed only for a `shared` catalog, and the
   `postgres` extension for a `cloud` catalog (MG-REQ-0194).

- Until: 0.10 (replaced by MG-REQ-0532 and MG-REQ-0538, decision 0200)
- Kind: behavior
- Verify: test `mg_req_0521_profile_needs_no_more_keys`
- Decision: 0042, 0197

### MG-REQ-0522 · Guarantee per table

Validation MUST compute and show, for each gold table, its guarantee level, and the reason
when it is not Verified.

1. MG-REQ-0522.1: `mergus validate` computes the level from the capabilities of the adapter that
   the `[gold]` profile names (from phase 0.10, that of MG-REQ-0532), without opening the storage. It computes the level only when stage
   1 finds no error. In the MVP every profile is DuckLake, so every gold table is level A and
   Verified.
2. MG-REQ-0522.2: human output prints, after the diagnostics on standard error, one line per gold
   table in model order: `guarantee <table>: <Guarantee> (level <level>)`. When the guarantee
   is not Verified, the line adds `: <reason>`.
3. MG-REQ-0522.3: the reason is fixed text, one per guarantee:
   - Correct: `copy over an unversioned store: no rollback or per-version audit`;
   - Live: `live mode: no summaries`, until phase 0.10.
4. MG-REQ-0522.4: with `--json`, a gold table that is not Verified gives a `diagnostic` of
   severity `warning`. It uses the next free `MG-05xx` code, names the table in `location`, and
   its `message` is the line of MG-REQ-0522.2. A Verified table emits no event. The
   `mergus_events` contract does not change.

- Kind: behavior
- Verify: test `mg_req_0522_guarantee_level_per_table`
- Phase: 0.5
- Decision: 0042

### MG-REQ-0523 · Format decides the level

The guarantee level MUST be the lower of what the storage format provides and what the
executor can pin. Location never changes the level. A table the executor cannot read MUST be
rejected with the rule and the fix.

- Kind: behavior
- Verify: test `mg_req_0523_level_is_min_of_format_and_executor`
- Phase: 0.13
- Decision: 0042, 0057

### MG-REQ-0524 · Concurrency needs a multi-client catalog

- Status: retired
- Reason: every catalog of MG-REQ-0532 takes several clients (decision 0200).
- Kind: behavior
- Verify: test `mg_req_0524_single_client_catalog_rejected_when_concurrent`
- Phase: 0.13

### MG-REQ-0525 · Never a wrong number

Whatever the guarantee level, a reader MUST never get a result mixing two data versions of
one table.

- Kind: behavior
- Verify: test `mg_req_0525_no_mixed_versions_at_any_level`
- Phase: 0.5
- Decision: 0042

### MG-REQ-0527 · One load of a table at a time

Two runs MUST NOT load the same raw table at once, whatever their environment. The second waits for the
first and then loads from its watermark. On one machine a load
is under way while its run holds the lock of MG-REQ-0503.3. From two machines, the first to record its
bound (MG-REQ-0465) loads, and the other stops with exit code 4, retryable, before writing a row; a
load that gave no sign for 10 minutes is taken over, and begins again, because its parts are on the other machine (MG-REQ-0469). The bound and the sign are in
`mergus.loads`, only for a store that several machines use.

- Kind: behavior
- Phase: 0.13
- Verify: test `mg_req_0527_one_load_of_a_table_at_a_time`
- Depends: MG-REQ-0465, MG-REQ-0469
- Decision: 0173, 0201

### MG-REQ-0528 · A folder of the network is named

`validate` and `doctor` MUST warn, with their own next free `MG-05xx` code and exit code 0, when the data or `files` are in a
folder of a network file system: a load is slower there, and stops when the network does. A SQLite catalog there is refused
(MG-REQ-0532.2). The documentation lists the file systems tested.

- Kind: behavior
- Phase: 0.10
- Verify: test `mg_req_0528_network_folder_warned`
- Decision: 0173, 0200

### MG-REQ-0529 · Published data survives a power cut

Before the pointer moves, every data file, catalog and document the publication names MUST be flushed to
the disk, with the directory that holds it, and after it the pointer and its directory. On Windows
the rename asks the system to write through. A test cuts the power of a virtual machine at each step and
reads what was published.

- Kind: behavior
- Phase: 0.13
- Verify: test `mg_req_0529_published_data_survives_power_cut`
- Depends: MG-REQ-0140
- Decision: 0173

### MG-REQ-0530 · A store that moved is read where it is

A store in a folder of this computer whose directory was moved or copied, to another folder or another machine,
MUST work from its new `location` as it did before, with no command to repair it:

1. MG-REQ-0530.1: when the catalog and its data are both inside the warehouse, the place of the data is the
   one the project gives today, never the one the catalog remembers. It holds for raw and gold, for every
   environment, and for every command, those that write included.
2. MG-REQ-0530.2: the first command that writes to a moved store makes its catalog name the new place, so
   that a reader outside Mergus that opens the catalog as the manifest gives it (MG-REQ-0254.8) finds the
   data there. The next publication writes the new place for every table, computed or not. No published
   manifest is rewritten (MG-REQ-0245).
3. MG-REQ-0530.3: before it writes anything, Mergus checks that the data files the current version needs
   are in the new place. When one is missing, it stops, names the file and the folder, and changes nothing.
4. MG-REQ-0530.4: a copy never reads or writes the store it was copied from, also when that one is still
   in its place and reachable.
5. MG-REQ-0530.5: `rollback` to a manifest that names another place than the one of today is refused with
   the next free `MG-12xx` code, whose fix is `mergus run`: its readers would be sent to a place that is
   gone, or to the store of somebody else.
6. MG-REQ-0530.6: a catalog in PostgreSQL, and a `data` that the project sets, keep the check
   of today: a place that differs from the one the catalog remembers is an error, whose message names both
   places and never says that another process holds the catalog.

- Kind: behavior
- Verify: test `mg_req_0530_moved_store_works_in_its_new_place`
- Phase: 0.10
- Depends: MG-REQ-0521, MG-REQ-0245, MG-REQ-0254, MG-REQ-1226
- Decision: 0175
