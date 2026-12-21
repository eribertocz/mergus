# Changelog

All notable changes to Mergus. Generated from the commit messages of `main`.

## 0.8.0 - 2026-12-22

Phase 0.8, Run unattended. Commits merged after the 0.7.0 release commit are listed here.

- Added: `mergus schedule`, `schedule status`, `pause` and `resume`, with `[schedule]` and
  `[[triggers]]` in `project.toml`, source triggers, the freshness of gold tables, retries of
  transient errors, the emergency brake and the `wall_time` limit of a model; `mergus why`;
  change classification, `mergus diff`, `promote` and `rollback`; `mergus status`, `lineage`,
  `audit --at`, alerts by webhook, `run status` and confirmations of irreversible actions;
  release binaries with checksums, signatures, SBOMs and SLSA provenance under the file names
  of the Ornis delivery contract C6 1.0, and the README.
- Changed: `mergus_manifest` 1.4.0 adds `base_manifest_id` and `source_commit`; the
  environment pointer `latest` has its schema; promote and rollback move the pointer by
  compare-and-swap under a publisher lease.
- Fixed: the run, catalog, journal and lock fixes listed below.
- Deprecated: nothing.
- Contracts produced: `mergus_manifest` 1.4.0, and the new `mergus_alert`, `mergus_audit_at`,
  `mergus_diff`, `mergus_lineage`, `mergus_rollback`, `mergus_run_status`, `mergus_schedule`,
  `mergus_status` and `mergus_why` 1.0.0; `mergus_run_report` 1.0.0 unchanged. Accepted: the
  Menura 1.3.0 catalog and inputs, pinned.

### Features

- feat(runtime): classify model changes (#656)
- feat(ops): mergus status and the health of each table at publication (#661)
- feat(runtime): mergus diff compares two environments in six sections (#657)
- feat(ops): mergus lineage with the version of each node (#662)
- feat(ops): audit a table at a time (#663)
- feat(runtime): mergus promote by compare-and-swap, mixed manifests in the prod store (#658)
- feat(catalog): list the manifests of an environment for audit --at (#663)
- feat(runtime): mergus rollback moves the pointer back to the previous manifest (#659)
- feat(ops): alerts by webhook, grouped by root cause (#664)
- feat(cli): confirm irreversible actions, add run status (#665)
- feat(quality): check expressions read only the model's row (#707)
- feat(project): [schedule] and [[triggers]] of project.toml (#589)
- feat(ports): the Spawner port, real and simulated (#589)
- feat: the publisher lease of run and backfill (#589)
- feat: the lease of promote and rollback, and the codes MG-0712 to MG-0718 (#589)
- feat(runtime): freshness of gold tables (#589)
- feat(runtime): the scheduler, its state and its status document (#589)
- feat: journal one load line per committed registry row (#589)
- feat(cli): schedule, schedule status, pause and resume (#589)
- feat: the checks of source triggers (#589)
- feat: freshness breaches at publication, in status and at the end of a run (#589)
- feat(ports): lock the run session's configuration (#708)
- feat(cli): warn MG-0719 and judge no table through an unread .py model (#589)
- feat(runtime): retries of transient errors and the emergency brake (#590)
- feat: the wall_time of a model stops its step and the run (#590)
- feat(cli): mergus why explains the last decision about a model (#590)
- feat: typed scheduler decisions for every scheduled table; why decided in mergus-runtime (#590)
- feat: changed inputs since the newest earlier run, raw loads with rows included (#590)

### Fixes

- fix(spec): resolve the roadmap rows after the merge (#654)
- fix(ops): lineage of publishing runs, columns from catalog_schema (#662)
- fix(runtime): verify a candidate's checksum before reusing it (#690)
- fix(runtime): per-run locks so cleanup spares live runs (#709)
- fix(runtime): never delete another run's candidate when moving ours (#709)
- fix(ops): address the review of #754 (#664)
- fix(ports): import File only where Unix uses it (#709)
- fix(cli): address review of run status and journal recovery (#665)
- fix(catalog): validate the pointer against its schema (#700)
- fix(source): stop a load on NULL keys before the first chunk (#710)
- fix(engine-duckdb): name the repeated key column, never its value (#693)
- fix(engine-duckdb): MG-0608 catalog shows no key value, singular count (#693)
- fix(ops): load a journal with a torn last line, fsync at stage boundaries (#692)
- fix(cli): claim an idempotency key by creating its record exclusively (#687)
- fix(catalog): a held pointer lock is a conflict, a swap that moved is a success (#689)
- fix(runtime): stop the work in flight at the wall-time deadline (#688)
- fix(runtime): resolve symbolic links before refusing a raw catalog inside the project (#691)
- fix(runtime): resolve symbolic links in raw_catalog too (#691)
- fix(cli): size the error catalog array to its 160 entries (#771)
- fix(build): build dev and test profiles with line-table debug info (#771)
- fix: read committed registry rows back instead of wrapping the ops adapter (#589)
- fix(xtask): count codes reserved by name as present in the error catalog (#589)
- fix(runtime): box the lease error of a publication (#589)
- fix(runtime): address the review of the scheduler and the lease (#589)
- fix(runtime): due tables join the pending run, lease race tests (#589)
- fix(cli): the finalizer removes lease, scratch and run lock after the journal (#589)
- fix(cli): --retries-left takes any integer from 0 as a u64 (#590)
- fix: changed raw inputs count loads of the environment only, names in one case (#590)
- fix(xtask): let release branches change the root README.md (#828)
- fix(ci): key the build cache by profile and cache each Linux part group (#831)
- fix(release): install the toolchain of rust-toolchain.toml by name in Alpine (#831)

### Refactoring

- refactor: judge freshness with mergus_catalog only (#661)
- refactor: split the long diff functions and bind the test's SQL values (#657)
- refactor(runtime): split the long promotion functions and bind the test's SQL text (#658)
- refactor(catalog): move the pointer history of audit --at into mergus-catalog (#663)
- refactor(cli): rollback held events through started and finished, shorter test (#659)
- refactor(cli): move the empty machine test doubles out of tests/mod.rs (#664)
- refactor(ports): move the extension types to their own module (#708)
- refactor: split the long functions of the scheduler (#589)
- refactor(cli): split the run, report MG-0719 with errors, finalizer tests (#589)
- refactor: keep the functions and files of #590 within the size limits (#590)

### Tests

- test(runtime): split the MG-REQ-1204 test into helpers (#656)
- test(runtime): record the NULL-key count in source fixtures (#710)
- test(ops): run the alert tests as one binary (#664)
- test(cli): show a model's owner on its incident (#594)
- test: the commands of schedule in schema, and status from phase 0.8 (#589)
- test(ports): split the lock tests and bind their paths (#708)
- test(cli): match removed paths by components, for Windows (#589)
- test(cli): check the interpreter tried without its separators, for Windows (#589)
- test(runtime): helpers of the scheduler safety tests are test-only (#590)
- test: one integration test binary per crate, cached Menura, simulation on Linux for pull requests (#790)
- test: share the helper modules once per test binary (#790)
- test: the Menura tests read the cached install of the action (#790)

### Continuous integration

- ci(release): attach verified binaries to a release; add the README (#666)
- ci(release): smoke test checks the version given by mergus schema (#666)
- ci: run the blocking checks as parallel jobs on each system (#778)
- ci: run each part through one composite action, in bash (#778)
- ci: parallel parts on Linux only, skip builds on spec branches (#778)
- ci: nextest, no debug info and one cache per system saved on main (#778)
- ci(guards): cancel the guards of an older push (#778)
- ci(release): release files under the C6 1.0 names with SLSA provenance (#786)
- ci(release): address review of the C6 release files (#786)

### Chores

- chore(spec): merge spec/model-steps into spec/extensions-spatial (#652)
- chore(spec): merge main into spec/early-release
- chore: lints of the scheduler (#589)

## 0.7.0 - 2026-12-13

Phase 0.7, Operate: the run journal and the `ops` tables, the run report, quality metrics and
profiles, the hash-chained audit log and `audit verify`, environments, withdrawn manifests,
DuckLake catalog locations and `data_path` in manifests, and forced schema changes. Produces
`mergus_manifest` 1.3.0 and the new `mergus_run_report` 1.0.0. Commits merged after the 0.6.0
release commit are listed here.

### Features

- feat(project): [ops] takes detail_days and summary_months (#579)
- feat(ops): journal, ops database, retention and metadata logs (#579)
- feat(cli): every command in a project journals its events into ops (#579)
- feat(cli): only run and backfill journal into ops (#579)
- feat(catalog): mark withdrawn manifests on rollback (#585)
- feat(contracts): manifest table entry gains definition, mergus_manifest 1.2.0 (#583)
- feat(runtime,cli): environments, physical tables per definition, reuse from prod (#583)
- feat(quality): quality results, failing-row samples, monitors and profiles in ops (#581)
- feat(ops): hash-chained audit log and audit verify (#587)
- feat(ops): run report and the actor of each run (#586)
- feat(cli,runtime): a run that reuses prod and computes gold publishes nothing (#583)
- feat(ports): Windows actor is the SID of the process token (#586)
- feat(runtime): DuckLake catalog location and data_path in manifests (#632)
- feat(run): force a breaking schema change with --force-schema and --reason (#582)

### Fixes

- fix(cli): register MG-1101 and tie the ops of a command to its output (#579)
- fix(ops): an invalid retention expires nothing (#579)
- fix(cli): warn MG-1101 for a failed commit, an unwritable ops directory and kept journals (#579)
- fix(quality): keep functions under the size limit and SQL free of format placeholders (#581)
- fix(ports): fail when the Windows SID cannot be read instead of inventing one (#586)
- fix(cli): MG-1205 is the cause of a withheld publication; stage 4 in its own module (#586)
- fix(cli): take the audited action from run_started (#587)
- fix: report every broken manifest and wait for the audit lock (#587)
- fix(ports): read the Windows host name from the Result of sysinfo (#587)
- fix: keep secret variable names and catalog words out of the audit code (#587)
- fix(cli): add data_path to the audit manifest test fixture (#593)

### Refactoring

- refactor: split the run report and its tests under the size limit (#586)
- refactor(cli): keep files and functions within the size limits after the merge (#583)
- refactor(cli): move the run id out of the output module (#586)
- refactor(cli): end a run in output/finish.rs and move the audit tests under ops (#587)
- refactor(runtime): keep publish_run within the size limit (#632)

### Style

- style(runtime): format the INV-09 test (#593)

### Tests

- test(ops): use the file system port and test-only helpers (#579)
- test(ops): bind SQL values and name no secret variable (#579)
- test(ops): write the refused accented name as an escape (#579)
- test(cli): build ops paths component by component (#579)
- test(catalog): keep the rollback test under the size limit (#585)
- test(catalog): compare the marker key by path components (#585)
- test(cli): split audit tests and list audit verify in the schema tests (#587)
- test(ports): read the expected account through the Process port (#586)
- test(ports): keep the account test helper inside the test (#586)
- test(cli): write the staging gold path portably in environment tests (#583)
- test(cli): reach the prod manifest through the catalog API in environment tests (#583)
- test(runtime): INV-09 hash chains verify under the simulator (#593)
- test(cli): keep the forced schema gate test under the schema gate tests (#582)

### Chores

- chore: update mergus-ops to 0.6.0 in Cargo.lock (#586)
- chore: record mergus-ops 0.6.0 in Cargo.lock (#581)

## 0.6.0 - 2026-12-10

Phase 0.6, Protect: files read into raw, PII handled at the door, the gold gate, protection of
sources, spill files and gold, and summaries built from integrity checks. Commits merged after
the 0.5.0 release commit are listed here.

### Features

- feat(menura): pin Menura 1.3.0 (#473)
- feat(ports): file system entries give kind, size and modification time (#474)
- feat(project): keys of a file table, copy mode and local location only (#474)
- feat(source): list the files of a table and name their columns (#474)
- feat(security): PII detector and keyed pseudonyms (#475)
- feat(runtime): load files of a file source into raw (#476)
- feat(runtime): apply PII decisions at extraction (#477)
- feat(project): `[pii]` keys take the column exactly as the table gives it (#477)
- feat(source): raw keeps the names of the file (#501)
- feat(project): accept column names as the table gives them (#528)
- feat(runtime): apply PII decisions to file sources (#519)
- feat(runtime): number database columns equal but for case (#530)
- feat(plan): number column names DuckDB cannot tell apart (#514)
- feat(runtime): hold new source columns that look personal (#478)
- feat(runtime): report held columns in the run and stop on required ones (#478)
- feat(security): PII labels follow lineage, gold gate and manifest labels (#479)
- feat(security): TLS, private spill directory, encrypted gold, verified extensions (#480)
- feat(runtime): assert INV-07 and INV-06 at runtime, with their tests (#482)
- feat(runtime): build summaries from integrity checks in step 4 (#481)
- feat(runtime): check ops rows, catalog documents and manifests for secrets (#482)
- feat(adapter,runtime): write adds the stream's missing columns, so raw gains an added source column (#547)
- feat(plan,cli): stage 4 checks the SQL safety gate from phase 0.6 (#573)

### Fixes

- fix: schema keywords of MG-REQ-0361, file and document size limits (#474)
- fix(project): a files source keeps every mode; only copy reads a local location (#474)
- fix(project): refuse an object-store location only in copy mode (#474)
- fix(security): split PII tests and key the HMAC once (#475)
- fix(runtime): satisfy clippy and reach files only through ports in tests (#476)
- fix(runtime): meet size and SQL checks for file loads (#476)
- fix(ports): no private link in the doc of connect_files (#476)
- fix(source): read file values strictly and keep declared types out of SQL (#476)
- fix(source): resolve the doc link to json_layout (#476)
- fix(project): key `[pii]` columns with patternProperties (#477)
- fix(cli): report the storage rules gate for phase 0.11 (#511)
- fix(runtime): apply the review of #515 for PII decisions (#477)
- fix(runtime): box the PII problem of InputError (#477)
- fix(source): describe the short form as hashed as cast, drop the structural path (#477)
- fix(source): read the file's own names, keep MG-0415 retired (#501)
- fix(source): read JSON keys exactly, never guess a file's names (#501)
- fix(runtime): match [pii] decisions of file tables on raw names (#519)
- fix(ci): update serde_json to 1.0.157 and set a sixty-minute limit on macOS (#548)
- fix(deps): update serde to 1.0.230 (#555)
- fix(runtime): report load lines and load file sources on run (#546)
- fix(runtime): split file_columns under the size limit (#546)
- fix(ports): check session parameters before TLS (#480)
- fix(runtime): box the unencrypted gold error to keep Stop small on Windows (#480)
- fix(runtime): check ops rows where they are written, not in an adapter (#482)

### Refactoring

- refactor(ports): move the secret helpers of PostgreSQL sources to session.rs (#476)
- refactor(runtime): keep load_table, open and the PII test under 50 lines (#477)
- refactor(source): keep read_file and the column-name test within size limits (#528)
- refactor(runtime): keep named_columns within the size limit (#519)
- refactor(cli): move the engine of each model next to the step events (#514)
- refactor(cli): assemble the work of a run in its own function (#514)
- refactor(cli): build the plan request of mergus plan in its own function (#479)
- refactor(ports): move PostgresSource next to its session parameters (#480)
- refactor(ports): split the protection of DuckDB and its tests to meet size limits (#480)
- refactor(runtime): move the logging file system of the publish tests (#481)
- refactor(runtime): split the steps of stage 6 and generalize the timed query (#481)
- refactor(runtime): split long summary functions and place SQL waivers (#481)
- refactor(cli): move the plan request of run and backfill to its own module (#480)

### Tests

- test(ports): the entry test of the real file system runs inside the crate (#474)
- test(source): move the PII checks to their own file and split pii_problems (#477)
- test(source): add the PII check tests file (#477)
- test(cli): source secret holds sslmode=verify-full (#480)
- test: protection tests use the ports, as clippy requires (#480)
- test: source secret fixtures hold sslmode=verify-full (#480)
- test(runtime): satisfy clippy in the INV-07 scenario (#482)
- test: meet the size, SQL and secret-variable checks (#482)
- test(runtime,adapter): failing tests of an added source column (#547)

## 0.5.0 - 2026-12-06

Phase 0.5, Test and publish: tests, quality gates and the verified publication of gold, with
its catalog validated by Menura, and `init --demo`. Commits merged after the 0.4.0 campaign
commit are listed here.

### Features

- feat(sim): inject every fault of MG-REQ-0161 (#341)
- feat(quality): check syntax, no clock functions, one query per table, incremental scope (#342)
- feat(catalog): catalog document store, manifest ids, hash chain and location check (#350)
- feat(contracts): mergus_manifest v1 schema, format checks and sealed manifests (#350)
- feat(ports): add a create-new write and a conditional put (#362)
- feat(catalog): publish in order and move the pointer by compare-and-swap (#362)
- feat(catalog): pin recipe per table, one snapshot per DuckLake catalog, typed pinned reads (#372)
- feat(mergus-menura): pin Menura 1.2.0 and check its documents (#373)
- feat(runtime): stage 6 publishes in order, all or nothing, with a level per table (#374)
- feat(cli): mergus validate shows the guarantee of each gold table (#374)
- feat(quality): tests before commit, block by default and warn, failure messages (#375)
- feat(catalog): catalog_schema and catalog_state documents (#377)
- feat(menura): validate and integrity-checks commands, schema gate, stale integrity checks (#378)
- feat(runtime): integrity checks on pinned versions, omitted checks, catalog_state checks (#379)
- feat(catalog): validate catalog documents against Menura 1.2.0, menura.* names (#380)
- feat(catalog): MG-0211 error file, contract version fixes in tests (#380)
- feat(runtime): withdraw evidence the executor does not read, check A-ext versions (#381)
- feat(project): add strict_integrity to project.toml (#382)
- feat(quality): strict integrity blocks with MG-0805, warnings propagate through lineage (#382)
- feat(plan): recompute the last lookback periods up to the run start (#383)
- feat(runtime): restore a failed run's tables from the pending record (#431)
- feat(runtime): one pending record per run, under its own lock (#431)
- feat(runtime): mergus run publishes its gold models through stage 6 (#441)
- feat(cli): init --demo creates a sample project that runs end to end (#386)
- feat(runtime): run the schema gate in stage 6 and move the phase to 0.5 (#452)
- feat(runtime): stage-6 failures are typed (#458)

### Fixes

- fix(sim): address the review of #345 (#341)
- fix(xtask): address the review of #353 (#351)
- fix(quality): apply the review of #346 against the answer to #343 (#342)
- fix(quality): apply the re-review of #346 (#342)
- fix(catalog): sealed examples, location and link checks in seal, level checks (#350)
- fix(runtime): in-place source errors name the source (#338)
- fix(runtime): derive in-place aliases from the attached sources (#338)
- fix(ports): interrupt a cancelled DuckDB query and type cancellation (#339)
- fix(adapter-ducklake): read table existence at the measured snapshot; test bytes scanned end to end (#340)
- fix(catalog): apply the review of #368 (#362)
- fix(quality): example keys from the first unique test, whole-table tests, bound SQL (#375)
- fix(runtime): quote the pinned-source view literal and split the integrity tests (#379)
- fix(runtime): split stage-6 helpers and align MG-0711 with decision 0070 (#441)
- fix(runtime): release the gold catalog after the commit of step 2 (#441)
- fix(runtime): release the gold adapter before the schema gate (#452)
- fix(runtime): skip pending records deleted by the winning run (#500)

### Refactoring

- refactor(engines): unpack the tuple parameters added in #335 (#339)
- refactor(cli): share the real-run test helpers of raw_off_run (#340)
- refactor(runtime): split stage 6 and its tests within the size limits (#374)
- refactor(runtime): move the stage 6 writers to their own module (#381)
- refactor(runtime): move the table fixtures of the publish tests to their own file (#382)
- refactor(cli): stage 6 reports its own failure as a diagnostic (#441)
- refactor(runtime): one gold session per publication (#458)

### Tests

- test(xtask): only adapters write storage, only mergus-catalog writes catalog documents (#351)
- test(sim): check the differential pairs of MG-REQ-0164 (#352)
- test(sim): name the seed of every failure and check pruning (#352)
- test(catalog): keep test helpers in cfg(test) modules; format (#350)
- test(catalog): split long tests under the size limit (#350)
- test(catalog): compare written paths by component (#362)
- test(runtime): log catalog paths with `/` on every platform (#374)
- test(runtime): INV-01, INV-05, INV-08 and failure semantics under the simulator (#376)
- test(runtime): document the simulation helpers and name the race outcome (#376)
- test(runtime): fit the size and SQL checks in the invariant scenarios (#376)
- test(catalog): split the catalog document tests to fit the size check (#377)
- test(runtime): simulate INV-03 and check INV-10 against Linux x86_64 outputs (#384)
- test(runtime): build the INV-10 model code without a format placeholder (#384)
- test(runtime): reader never sees a partial publication (#385)
- test(runtime): only gold models reach catalog_schema (#385)
- test(runtime): step 2 releases the gold before the integrity checks (#441)
- test(cli): cover MG-REQ-0719.4 to .6 and keep the finalizer's warnings (#441)
- test(cli): keep the demo test under the function size limit (#386)
- test(cli): keep the schema gate test under 50 lines (#452)
- test(runtime): keep the release test under 50 lines (#452)
- test(runtime): keep stage-6 helpers within the size and SQL checks (#458)

### Continuous integration

- ci: cache the DuckDB extensions directory between runs (#348)
- ci: save the DuckDB extension cache even when the job fails (#359)
- ci: save the DuckDB extensions under a unique key per run (#359)
- ci: allow sixty minutes for a cold cache on Linux (MG-REQ-0166)
- ci: sixty-minute cold-cache limit on Linux (#439)

### Chores

- chore(deps): update yanked pin-project-lite 0.2.18 to 0.2.19 (#380)

## 0.4.0 - 2026-11-30

Phase 0.4, Transform: models and the run's stages and gates. SQL and Python models run end
to end into work. The first phase 0.4 work, merged before the 0.3.0 campaign, is listed
under 0.3.0.

### Features

- feat(engine-polars): subprocess level with schema from empty frames and an isolated child (#260)
- feat(engine-polars): a model file that does not load is MG-0619 (#260)
- feat(ports): FileSystem::rename, real and simulated with a crash before or after it (#264)
- feat(runtime): run cycle with stages, plan-driven execution, candidates, resume and cancellation (#264)
- feat(runtime): run finalizer and run limits (#265)
- feat(cli): run and backfill commands, with idempotency keys (#266)
- feat(project): the [limits] of project.toml in Configuration (#266)
- feat(cli): step_started and step_finished for each computed step (#266)
- feat(cli): a run names the raw input, Polars step or extraction it cannot execute yet (#266)
- feat(cli): idempotency keys claim exclusively and release retryable results (#320)
- feat(runtime): run the Polars steps of a .py model in a run (#317)
- feat(project): one cycle check over .sql and .py models, with exact lines (#314)
- feat(runtime): SQL segments read raw and seeds, attached read-only at one snapshot (#316)
- feat(runtime): extractions and seed loads before segments (#318)
- feat(cli): a run prepares its inputs and extracts before segments (#318)
- feat(runtime): a load stops between chunks when the run is cancelled (#318)
- feat(runtime): MG-0630 for a seed that cannot be loaded, MG-0709 for a missing zone (#318)
- feat(runtime): a read of raw.<source>__<table>__changes extracts the table (#318)
- feat(runtime): a model reads a raw = false source in place in its segment (#318)
- feat(project): raw.<source>__<table>__changes is known for sources that keep raw (#318)
- feat(engines): cancellation stops a running Polars child and DuckDB segment (#297)
- feat(adapter): size of a table's DuckLake files at a snapshot (#307)
- feat(runtime): bytes scanned measured at the raw snapshot, for the run limit (#307)

### Fixes

- fix(engine-polars): test helpers under cfg(test), unused import (#260)
- fix(engine-polars): next free codes MG-0611 and MG-0612, sizes, no secret prefix in tests (#260)
- fix(engine-polars): renumber the codes to MG-0618 and MG-0620 after main (#260)
- fix(engine-polars): renumber the codes to MG-0627, MG-0628 and MG-0629 after main (#260)
- fix(engine-polars): no module shadowing, names kept inside the work directory, robust child, CI venv (#260)
- fix(runtime): catalog size for MG-0704, test helpers only in tests, no sleep (#264)
- fix(runtime): split stage 1 and the long tests, MG-0704 lists run rules, shorter architecture (#264)
- fix(runtime): review of #299: identifiers and mixed cycles in stage 1, layout order, adopted plan, panics, first failure, run id, durable rename (#264)
- fix(runtime): build work-zone paths one component at a time, so Windows separators match (#264)
- fix(runtime): re-review of #299: MG-0508 for the scratch directory, layout.md order, rows renamed before complete.json, no extra reads without Python (#264)
- fix(runtime): test wall time before each segment, clean scratch on a failed start (#265)
- fix(engine-duckdb): a rejected SQL is MG-0708, listing MG-REQ-0710 (#266)
- fix(cli): an idempotency record is written whole, and keyed output streams (#266)
- fix(cli): a run fails for an extraction only when a planned step reads its table (#266)
- fix(project): a [limits] wall_time too large to hold is an invalid configuration (#266)
- fix(cli): a crashed keyed call leaves its claim whole, the catalog holds MG-1315 (#320)
- fix(cli): claims appear whole, a reclaim moves only the record it read, temporary names are unique (#320)
- fix(cli): no Python interpreter for the Polars steps is MG-0629 (#317)
- fix(cli): MG-0629 covers a missing interpreter; check the bytes of a Polars step (#317)
- fix(cli): an idempotency key is held by an operating-system lock for the whole call (#320)
- fix(runtime): raw segments hide the raw connection, and a run wires raw into SQL steps (#316)
- fix(runtime): attach failures name the catalog or source with the kind only (#318)
- fix(runtime): a source a segment cannot attach takes its extraction's code (#318)
- fix(runtime): in-place sources attach under their source name, with typed errors (#330)
- fix(runtime): the last extraction releases raw, ops and the attached sources (#330)

### Refactoring

- refactor(runtime): a step's panic guard in a function of its own, under the size limit (#266)
- refactor(ports): DuckLakeCatalog in a module of its own (#316)
- refactor(cli): find the model of a step in its own function (#317)
- refactor(cli): the outcome of a record in a function of its own, under the size limit (#320)
- refactor(cli): name the type of a located Python (#317)
- refactor(runtime): shorter SqlWork::run and leak test, under the size limit (#316)
- refactor(runtime): the next chunk of a load in a function of its own (#318)
- refactor(runtime): functions under the size limit (#318)
- refactor(ports): the run's cancel token lives in mergus-ports (#297)

### Style

- style: format the Polars work (#317)

### Tests

- test(engine-polars): split the isolation test under the size limit (#260)
- test(engine-polars): the isolation test passes every allowlisted variable, counters end lines with LF (#260)
- test(project): the limits of Configuration in a test of their own, under the size limit (#266)
- test(cli): a step the result does not read returns a LazyFrame (#317)
- test(cli): run the binary through the Process port (#317)
- test(project): split the cycle test under the size limit (#314)
- test(cli): compare the listing without a clone (#320)
- test(runtime): name the type of what the probes saw (#318)
- test(runtime): the columns of the inputs in a function of their own (#318)
- test(cli): check the work zone of a Polars run in its own function (#317)
- test(runtime): the DuckDB file of the raw-off test is test code (#318)
- test(cli): bind the sale ids of the raw = false source files (#330)
- test(cli): write the catalog paths as TOML literal strings (#330)
- test(engines): cancellation tests meet the size and SQL checks (#297)
- test(runtime): split the bytes-scanned limit test under 50 lines (#307)

### Continuous integration

- ci: install hash-pinned polars before the blocking checks (#260)
- ci(engine-polars): macOS CoreFoundation variable, python3 in the Windows venv, polars for traceability (#260)

## 0.3.0 - 2026-11-29

Phase 0.3, Extract: sources, loads and source care, storage, the adapter contract and
secrets. Sources land in encrypted raw on DuckLake, and an interrupted load resumes.
It also carries the first work of phase 0.4 (SQL and Python models, the plan's
execution fields), merged before the release's simulation campaign.

### Features

- feat(project): close the source schema with the keys of MG-REQ-0376 (#149)
- feat(xtask): only mergus-ports depends on keyring, under real (#148)
- feat(security): secret resolution chain over a Keychain port (#148)
- feat(adapter): StorageAdapter trait and capability check (#150)
- feat(ports): Database port with the ducklake extension pinned and cached (#157)
- feat(project): accept `engine` in database and files sources (#152)
- feat(source): check engines, incremental keys and delete policies (#152)
- feat(project): accept a DuckDB file source without a connection (#182)
- feat(xtask): treat mergus-adapter as a shared layer-3 crate (#179)
- feat(security): mergus secret set stores a value read from standard input (#153)
- feat(adapter): add AdapterError::VersionUnavailable, mark it non-exhaustive (#158)
- feat(adapter-ducklake): DuckLake adapter, invisible until commit, safe expire (#158)
- feat(security): mergus secret set accepts --dry-run (#153)
- feat(ports): read DuckDB files and PostgreSQL read-only through DuckDB (#163)
- feat(runtime): storage profiles of each zone, separate raw and gold stores (#197)
- feat(cli): mergus validate reports MG-0501 from mergus-runtime (#197)
- feat(security): mergus doctor shows the origin of each secret reference (#204)
- feat(source): require engine postgresql or duckdb on copy database sources (#183)
- feat(source): attach DuckDB files read-only and identify the engine (#183)
- feat(source): read declared tables with pushdown and keyset chunks (#193)
- feat(adapter): structured pin recipe, pin_recipe takes the table (#212)
- feat(certify): conformance kit that runs on the DuckLake adapter (#192)
- feat(ports): encrypted DuckLake attach, timestamps and decimals in DuckLake (#194)
- feat(runtime): write raw encrypted, with current and changes tables (#194)
- feat(source): connect and live not copied, breaking changes stop the table, read times (#199)
- feat(source): source care: replica, load budget, brake, window, index check, plan impact (#200)
- feat(runtime): load registry, raw retention and raw off (#195)
- feat(cli): plan shows raw-off sources and raw retention (#195)
- feat(ports): protected PostgreSQL session parameters (#223)
- feat(source): incremental loads by chunks with overlap, deletes, resume and late rows (#198)
- feat(plan): evaluate every gate of stage 4 before execution (#242)
- feat(security): clean environment for the Python process (#241)
- feat(security): the Python environment is an allowlist (#241)
- feat(engine-duckdb): segment sessions with macros, adaptive transport, order-free hashes, exact values (#243)
- feat(project): SQL models as steps with bound parameters and a prepared schema (#240)
- feat(security): python_command returns the finished Python command (#241)
- feat(project): typed run parameters, schema on empty inputs, MG-0601 to MG-0603 (#240)
- feat(ports, engine-duckdb): stream Arrow IPC boundaries batch by batch (#243)
- feat(contracts): plan contract 1.1.0 with execution fields (#245)
- feat(plan): leave the plan 1.1.0 execution fields unset (#245)
- feat(ports, engine-duckdb): stream the step's result batch by batch to both transports (#243)
- feat(plan): segments, boundaries, type passport, Polars level and non-determinism (#261)
- feat(project): macros in a sandboxed session, unique safe names, fingerprint by use, typed small seeds (#258)
- feat(engine-duckdb): history tables with change detection, deletes, as_of and the changes view (#263)
- feat(project): reserve Mergus's own macro name as_of (#258)
- feat(ports): parse a scalar macro's select list with the definition bound (#258)
- feat(plan): full, incremental by period or key, backfill, history options and storage (#262)
- feat(ports): Python port that reads a file's tree without importing it (#257)
- feat(plan): backfill full and confirmed history models whole (#262)
- feat(project): model options by and deletes (#262)
- feat(project): Python model steps, engines, wiring, eager calls and lib fingerprints (#259)

### Fixes

- fix(ports): use keyring 3 with the synchronous Secret Service (#148)
- fix(ports): put the ATTACH waiver directly above its literal (#157)
- fix(certify): call pin_recipe with the table, refuse an empty recipe (#192)
- fix(source): start a table's read before its DESCRIBE, cover dropped and added columns (#199)
- fix(source): answer the review of #227: budget chunks, key order, typed errors (#200)
- fix(runtime): order the last watermark and record failed raw-off loads (#195)
- fix(runtime): give every failed raw load an error code (#195)
- fix(source): answer the review of #234 from decision 0049 (#198)
- fix(runtime): rows read, watermark and readers on resume (#198)
- fix(plan): take the existence map and report not_applicable gates (#242)
- fix(engine-duckdb): put the SQL waiver above the literal it covers (#243)
- fix(plan): answer the review of #249 (#242)
- fix(engine-duckdb): declared output schema, checked Parquet inputs, kept zones, typed hashes (#243)
- fix(engine-duckdb): check declared schemas and results with no rows, guard against icu (#243)
- fix(engine-duckdb): accept exact widenings, check icu after macros, remove failed boundaries (#243)
- fix(project): period parameters are TIMESTAMPTZ, refusals apart from faults (#240)
- fix(runtime): EncryptedConnection forwards describe and create_empty_table (#240)
- fix(contracts): incremental steps as step.incremental, real gate names in examples (#245)
- fix(ports, engine-duckdb): stream with DuckDB's streaming execution, clean up scratch spills (#243)
- fix(engine-duckdb): report an unremovable scratch database as itself (#243)
- fix(project): keep the tests of #258 within the size limits and SQL formatting rules (#258)
- fix(project): seed columns in declaration order, overloads parsed in their own form, stronger sandbox tests (#258)
- fix(plan): one segment per .sql model, window calls, OFFSET alone, columns by step (#261)
- fix(engine-duckdb): history ranges never inverted, by column must be a time (#263)
- fix(engine-duckdb): NULL history keys fail, rollback keeps the run's error (#263)
- fix(plan): give the fingerprint test's model the fields of main (#258)
- fix(project): by and deletes only in a model's options (#262)
- fix(ports): Python port timeout, iterative tree walk, skipped empty interpreters (#257)
- fix(plan): refresh errors take MG-0604 to MG-0606 (#262)
- fix(cli): refresh errors of the plan are coded diagnostics (#262)
- fix(project): reject every binary-operation return as MG-REQ-0613.2 now says (#259)
- fix(project): positional-only parameters, syntax errors and async steps reported once (#259)

### Refactoring

- refactor(source): locate keys with mergus-project, not toml (#152)
- refactor(source): share one quote_identifier between the read and DESCRIBE (#199)
- refactor(project): move the accessors of ProjectError to their own file (#240)
- refactor(project): move the message helpers of ProjectError to their own file (#258)
- refactor(project): read the seed declarations in their own function (#258)
- refactor(project): record the macros of a file in their own function (#258)
- refactor(errors): renumber history errors MG-0604..0607 to MG-0607..0610 (#263)

### Style

- style(runtime): collapse nested ifs that clippy reports (#197)

### Tests

- test(security): split the MG-REQ-1001.3 assertions into their own test (#148)
- test(adapter): keep the MG-REQ-0287 test under 50 lines (#150)
- test(xtask): only mergus-security resolves secrets (#151)
- test(adapter-ducklake): log attaches without an SQL-like literal (#158)
- test(adapter-ducklake): let the real test install ducklake on first use (#158)
- test(adapter-ducklake): fail the real DuckLake test in CI when ducklake is missing (#158)
- test(ports): install the signed extensions in CI and check the attach error (#163)
- test(runtime): test helpers return errors instead of unwrapping (#197)
- test(runtime): split the profile tests under the size limits (#197)
- test(adapter-ducklake): delegate the new Database extension methods in the test wrapper (#158)
- test(runtime): split raw tests into functions of at most 50 lines (#194)
- test(source): split the MG-REQ-0407 tests and place the SQL waiver for the stricter checks (#199)
- test(source): split the source care tests, bind the recorded answers (#200)
- test(cli): build the DuckDB file path with the platform separator (#200)
- test(runtime): split registry and retention tests into functions of at most 50 lines (#195)
- test(cli): record the protected secret value in the care tests (#223)
- test(source): expect the protected secret value in the replica test (#223)
- test(sim): INV-04 under the simulator, per pull request and in the release campaign (#239)
- test(sim): keep the scenario's step within the function size limit (#239)
- test(sim): compare every raw row and simulate 24 hours in the campaign (#239)
- test(plan): pin the plan contract to 1.1.0 (#245)
- test(plan): describe boundary widths in prose (#261)
- test(project): by and deletes are model options (#262)
- test(plan): mark the refresh tests as test code (#262)
- test(plan): split the refresh tests under the size limits (#262)
- test(ports): macOS CoreFoundation variable and busy scripts in Python tests (#257)
- test(cli): mergus plan reports MG-0604 and MG-0605 (#262)
- test(runtime): INV-04 fixture compares a missing __changes as a state (#290)

### Build

- build(ports): link Parquet into the bundled DuckDB (#163)
- build: build the bundled DuckDB without DEBUG in dev builds (#163)

## 0.2.0 - 2026-11-24

Phase 0.2, Read and plan: project layout and configuration, the plan, the commands
`mergus validate`, `plan`, `ls` and `--json`, the error catalog and the events contract.

### Features

- feat(xtask): release scope accepts the root Cargo.lock and members inherit the version (#74)
- feat(cli): create the mergus-cli crate with the product name in one constant (#75)
- feat(xtask): add the error-catalog check (#76)
- feat(project): read models from the layout and check names (#77)
- feat(project): read project.toml and sources with schemas and canonical JSON (#78)
- feat(project): keep the schemas in the crate and the source schema open (#78)
- feat(project): read folder mergus.toml and resolve model options with origins (#79)
- feat(project): reject literal secrets in configuration files (#91)
- feat(ports): arguments and current directory in Environment, real Environment and Random (#81)
- feat(cli): --json events, exit codes and mergus validate (#81)
- feat(cli): human output modes, error layout and errors grouped by file (#82)
- feat(project): stable identifiers and ids.toml (#106)
- feat(cli): mergus schema, init, new model and add source (#84)
- feat(project): SQL parser port, known references and read-only SQL (#80)
- feat(project): return the resolved references of each SQL model (#83)
- feat(plan): fingerprints, decisions and the mergus_plan artifact (#83)
- feat(project): reject reference cycles between models (#133)
- feat(ports): real SqlParser over DuckDB, wired into mergus validate (#127)
- feat(cli): selection, settings, explain and plan (#111)

### Fixes

- fix(xtask): fail MG-REQ-1739.5 on a member without any version (#90)
- fix(project): sort configuration problems by line, code and key (#79)
- fix(cli): read the user configuration file through mergus-project (#111)

### Refactoring

- refactor(xtask): extract the gate findings of release-gates (#74)
- refactor(project): extract the UTF-8 check of configuration files (#79)
- refactor(cli): split init and its test under 50 lines (#84)
- refactor(ports): drop the real SQL parser until #123 (#80)
- refactor: wrap SHA-256 in mergus-contracts (MG-REQ-0186) (#83)
- refactor(cli): share the collection of project problems (#111)
- refactor(cli): split mergus plan and its test under 50 lines (#111)

### Tests

- test(project): split the MG-REQ-0305 layout test under 50 lines (#77)
- test(project): split the literal-secret test and build its key marker (#91)
- test(cli): split long rule tests under the size limit (#81)
- test(project): write the SQL of the cycle tests as literals (#133)
- test(ports): write the SQL of the COPY test as a literal (#127)
- test(ports): compare SQL trees as JSON values (#127)

### Build

- build(project): lift the jsonschema =0.20.0 pin to 0.63 (#104)
- build(deny): scoped exceptions for tiny-keccak and RUSTSEC-2026-0543 (#126)

### Chores

- chore(deny): allow MIT-0 license (#99)

### Continuous integration

- ci: thirty-minute limit for the ci and traceability jobs (#138)
- ci: sixty-minute limit for the Windows ci job (#142)

## 0.1.0 - 2026-11-21

Phase 0.1, Foundations: repository, CI guards, specification tool, ports, simulator
skeleton and contract schemas.

### Features

- feat(scripts): add repository setup script (#1)
- feat(xtask): add the scope, commit-format and session-identity guards (#9)
- feat(xtask): add the independent-review, issue-format, pr-format, deny-rules and repository-settings guards (#10)
- feat(xtask): add the traceability report and `cargo xtask ci` (#11)
- feat(ports): add the ports and their simulated implementations (#13)
- feat(xtask): accept a reason argument in the scope guard (#46)
- feat(sim): add seeded runs, replay, shrinking and accelerated time (#14)
- feat(contracts): add schema layout, generated types and validation before emitting (#15)
- feat(contracts): add the compatibility guard, minor-version reads and canonical JSON (#16)
- feat(xtask): add the license-headers and governance-files checks (#17)
- feat(xtask): check the DCO sign-off of fork commits in commit-format (#17)
- feat(xtask): add release-gates, release-trigger and owner-queue (#18)
- feat(xtask): check contract VERSION files against schema changes (#59)

### Fixes

- fix(scripts): pin required checks to GitHub Actions (#1)
- fix(xtask): write paths in findings with `/` on every system (#38)
- fix(xtask): handle paths by components and print them with `/` (#38)
- fix(xtask): run no guard in `cargo xtask ci` and require nine guards (#38)
- fix(spec): sort specification files the same way on every system
- fix(xtask): count skipped required checks as green in owner-queue (#18)
- fix(xtask): drop spec/status.md from the generated-file lists (#60)

### Refactoring

- refactor(xtask): split `type_of` of the contract generator under 50 lines (#15)

### Tests

- test(sim): split the scenario helpers to stay under 50 lines (#13)

### Build

- build: add workspace, pinned toolchain, lints, xtask and `just check` (#5)
- build: add `cargo xtask check-boundaries` to `just check` (#6)
- build: add the content checks to `just check` (#7)
- build: add the cargo-deny dependency policy to `just check` (#8)
- build: check out every text file with LF line endings (#15)

### Continuous integration

- ci: add the guard workflow from the base commit and the CI workflow (#12)
- ci: re-run the head's independent-review check on pull request comments (#12)
- ci: fetch main before `cargo xtask ci` (#12)
- ci: add the deny-rules and repository-settings guards (#12)
- ci: require the checks of MG-REQ-1727 and drop tree checks from the guards (#46)
- ci: wait for the guards run to complete before re-running independent-review (#52)
- ci: run the contract-compatibility guard in the scope job (#52)

### Documentation

- docs(spec): initial Mergus specification, workflow and agent setup
- docs(spec): the specifier session reviews implementation pull requests
- docs(spec): implement issues one at a time (MG-REQ-1714)
- docs(spec): allow parallel issues that change no file in common (MG-REQ-1714)
- docs(spec): give implementers the explanatory text of their rules' files
- docs(spec): state what the boundary check enforces (#20)
- docs(spec): define what the content checks enforce (#23)
- docs(spec): define the CI guards and deny.toml (decision 0003)
- docs: add license, pledge and governance documents (#26)
- docs: adopt the Contributor Covenant 2.1 by reference (#26)
- docs(spec): report implementation status on GitHub, not in the chat
- docs(spec): define the scope of the traceability report (#33)
- docs(spec): require portable paths (MG-REQ-0189)
- docs(spec): guards run only from the base (decision 0005)
- docs(spec): contract-compatibility is a guard (decision 0005)
- docs(spec): print the rule status on demand instead of storing it (#43)
- docs(spec): checks of the tree alone run in CI, not as guards (decision 0007)
- docs(spec): keep spec/status.md until the spec-check guard is gone (#43)
- docs(spec): regenerate spec/status.md for MG-REQ-1727
- docs(spec): accept Rust's `reason = "…"` as the written reason (MG-REQ-1731.5)
- docs(spec): MG-REQ-1731.5 checks Rust files only
- docs(spec): AI-ready with no AI inside (decision 0008)
- docs(spec): review items for MG-REQ-0190 and MG-REQ-0191
- docs(spec): exact criteria for license, DCO, governance and release checks (decision 0009)
- docs(spec): agents are first-class users (decision 0010)
- docs(spec): AI-native architecture principle and guarantees (decision 0010)
- docs(spec): agents best in class (decision 0011)
- docs(spec): run contract-compatibility inside the scope job
- docs(spec): contract version format; implementers write nothing in chat
- docs(spec): define release gate lines and the owner queue output (#63)
- docs(spec): contracts Mimus needs from Mergus; one MCP server per module
- docs(spec): a skipped required check counts as green in the owner queue
- docs(spec): MCP server inside the repository, actor kind, review report

### Reverts

- revert: stop fetching main in the ci workflow (#12)
