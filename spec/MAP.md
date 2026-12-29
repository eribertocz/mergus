---
id: MAP
title: Where each topic lives
crate: none
phase: "0.1"
status: draft
depends_on: []
---

# Map

For the specifier. Find the area of your change, then open only its files.
Implementers never use this map: they use `just spec-context`.

| If the work is about | Area | Files |
|---|---|---|
| Rules every session follows | — | [kernel.md](kernel.md) |
| How the specification is written | — | [README.md](README.md) |
| Roles, issues, pull requests, reviews, releases | governance | [workflow](governance/workflow.md), [enforcement](governance/enforcement.md) |
| What each CI guard checks | governance | [guards](governance/guards.md) |
| Release policy: themes, dates, freeze, patches | governance | [releases](governance/releases.md) |
| Vocabulary | — | [glossary.md](glossary.md) |
| What Mergus does, data flow, neighbouring modules | architecture | [overview](architecture/overview.md) |
| Crates and repository layout | architecture | [crates](architecture/crates.md) |
| Dependency direction, single writers | architecture | [boundaries](architecture/boundaries.md) |
| I/O isolation | architecture | [ports](architecture/ports.md) |
| Invariants INV-01 to INV-10 | architecture | [invariants](architecture/invariants.md) |
| Test levels, simulator, traceability | architecture | [testing](architecture/testing.md) |
| Each test level as a rule, nightly runs, reproducible builds (phase 0.9) | architecture | [test-levels](architecture/test-levels.md) |
| Code style rules | architecture | [code](architecture/code.md) |
| Product guarantees (correctness, measured efficiency, optional AI, owners) | architecture | [principles](architecture/principles.md) |
| Which contracts exist, versioning, compatibility | contracts | [overview](contracts/overview.md) |
| catalog_schema / catalog_state for Menura, tokens, type mapping | contracts | [menura-catalog](contracts/menura-catalog.md) |
| Pinned Menura release, install, version check, validate, integrity checks, summaries, schema gate | contracts | [menura-inputs](contracts/menura-inputs.md) |
| Finding, fetching and reading the Menura program (phase 0.10) | contracts | [menura-program](contracts/menura-program.md) |
| Manifest, pointer, catalog layout | contracts | [manifest](contracts/manifest.md) |
| Manifest schema, member types and formats | contracts | [manifest-schema](contracts/manifest-schema.md) |
| `--json` events, exit codes | contracts | [events](contracts/events.md) |
| Ops tables | contracts | [ops-tables](contracts/ops-tables.md) |
| Storage adapter trait, conformance kit | contracts | [adapter](contracts/adapter.md) |
| Project folders, model files, naming, publication by folder | project | [layout](project/layout.md) |
| `project.toml`, config validation, version pin, literal secrets | project | [project-toml](project/project-toml.md) |
| Names of tables: schema and name, inputs and their local names, what is published (phase 0.10) | project | [names](project/names.md) |
| Folder `mergus.toml`: when and how a model runs, precedence | project | [folder-config](project/folder-config.md) |
| Declared DuckDB extensions, geometry columns, spatial files | project | [extensions](project/extensions.md) |
| Identifiers of models, sources, columns; `ids.toml` | project | [identifiers](project/identifiers.md) |
| explain, config, suggest, mv, fmt, contract lock | project | [tools](project/tools.md) |
| `sources/*.toml`, modes, raw names, source schema changes | extract | [sources](extract/sources.md) |
| File sources: Parquet, CSV, JSON; new and changed files; file registry | extract | [files](extract/files.md) |
| Excel files (phase 0.10) | extract | [excel](extract/excel.md) |
| A connection written in Python; data enters only by a connection (phase 0.10) | extract | [python](extract/python.md) |
| Full and incremental loads, overlap, deletes, resume, snapshots | extract | [loads](extract/loads.md) |
| Replica, load budget, brake, window, index check | extract | [source-care](extract/source-care.md) |
| REST APIs | extract | [rest](extract/rest.md) |
| Zones raw / work / ops / gold | storage | [zones](storage/zones.md) |
| Raw layer | storage | [raw](storage/raw.md) |
| Storage profiles and guarantee levels | storage | [profiles](storage/profiles.md) |
| The one store in SQLite or PostgreSQL, operations, encryption, reading without Mergus (phase 0.10) | storage | [catalogs](storage/catalogs.md) |
| The four parts of a project and where each one is; the work folder (phase 0.10) | storage | [places](storage/places.md) |
| How long versions are kept, who deletes what, updates (phase 0.10) | storage | [deletion](storage/deletion.md) |
| What a model is, by Pauta: declaration, checks, examples, parts, history, stored, breaking changes (phase 0.10) | model | [pauta](model/pauta.md) |
| SQL models | model | [sql](model/sql.md) |
| File layout of published tables: partitions and order | model | [layout](model/layout.md) |
| Model steps, one language per model, the `.sql` form, the Polars child and its streams, preview | model | [steps](model/steps.md) |
| The Python that runs the models: managed until 0.10, then the person's own; `mergus python` | model | [python-environment](model/python-environment.md) |
| The Python inside a model: comments, parts to look at (phase 0.10) | model | [free-python](model/free-python.md) |
| `files/`: what the Python of a model may do; a model computed every so often (phase 0.10) | model | [files](model/files.md) |
| Predictions: nothing special, retired | model | [predictions](model/predictions.md) |
| `lib`, imports, row functions; Polars models as functions until 0.10 | model | [python](model/python.md) |
| Run and project parameters, until 0.10 | model | [parameters](model/parameters.md) |
| Preset functions, retired | model | [presets](model/presets.md) |
| Segments, boundaries, non-determinism | model | [engines](model/engines.md) |
| Macros and `lib`, until 0.10 | model | [reuse](model/reuse.md) |
| Refresh by period and by key, until 0.10; backfill | model | [refresh](model/refresh.md) |
| History tables, until 0.10 | model | [history](model/history.md) |
| Raw first: each table alone, models on complete raw, going on without one, loading alone, nothing changed (phase 0.10) | run | [raw-and-models](run/raw-and-models.md) |
| Six stages, failures, resume, cancel, finalizer | run | [stages](run/stages.md) |
| Fingerprints, plan artifact | run | [plan](run/plan.md) |
| Gates before execution | run | [gates](run/gates.md) |
| Freshness, `[schedule]` and `[[triggers]]`, the publisher lease, coalescing | run | [scheduling](run/scheduling.md) |
| `mergus schedule`, its state, retries, brake, time limits, `why` | run | [scheduler](run/scheduler.md) |
| Tests, actions, locked output | quality | [tests](quality/tests.md) |
| How tests run, monitors, profiles | quality | [evaluation](quality/evaluation.md) |
| Publication order, all-or-nothing | publish | [sequence](publish/sequence.md) |
| Publication levels, safe degradation | publish | [levels](publish/levels.md) |
| Several machines and environments on one store (phase 0.13) | publish | [shared-stores](publish/shared-stores.md) |
| Secret references and resolution | security | [secrets](security/secrets.md) |
| Four identities, least privilege | security | [identities](security/identities.md) |
| PII decisions, detector, labels, gold gate | security | [pii](security/pii.md) |
| Sandbox, TLS, encryption, audit chain, forget, supply chain | security | [protection](security/protection.md) |
| Threat model, private local files, key wrapping, bounded Python child | security | [threat-model](security/threat-model.md) |
| Programs a project names, what children receive, personal values on screen | security | [programs](security/programs.md) |
| run_id, journal, retention, run report | observability | [journal](observability/journal.md) |
| Status, lineage, audit at time, alerts, OTel, OpenLineage | observability | [insight](observability/insight.md) |
| Environments, physical tables, dev raw | environments | [environments](environments/environments.md) |
| diff, promote, rollback | environments | [promotion](environments/promotion.md) |
| Command map, init, selection, precedence | cli | [commands](cli/commands.md) |
| Irreversible actions confirm | cli | [confirmation](cli/confirmation.md) |
| run status: how a run goes, waiting for its end | cli | [run-status](cli/run-status.md) |
| Output modes and error layout | cli | [output](cli/output.md) |
| Error code catalog | cli | [errors](cli/errors.md) |
| English and Spanish: message files, choosing the language | cli | [languages](cli/languages.md) |
| Idempotency keys | cli | [idempotency](cli/idempotency.md) |
| Performance targets | cli | [performance](cli/performance.md) |
| UI architecture, ecosystem rule, two modes, users (phases 0.11 and 0.12) | ui | [integration](ui/integration.md) |
| UI sections, capabilities, identity, the bar of every screen (phases 0.11 and 0.12) | ui | [experience](ui/experience.md) |
| Model Studio: the one page of a model, its editor, its publication, layers (phases 0.11 and 0.12) | ui | [model-studio](ui/model-studio.md) |
| `mergus ui`, local server, HTTP API, live events, saves (phase 0.10) | ui | [api](ui/api.md) |
| Frame, Home, Data, Runs, Environments, Incidents, Settings (phases 0.11 and 0.12) | ui | [sections](ui/sections.md) |
| Connections and Models, the two lists (phase 0.11) | ui | [lists](ui/lists.md) |
| Map, side panel, column lineage (phase 0.11) | ui | [map](ui/map.md) |
| Design tokens, manifest and messages of the pieces (phase 0.10) | ui | [host](ui/host.md) |
| Code, build, libraries and tests of the UI (phase 0.10) | ui | [build](ui/build.md) |
| From a file or a database to a published table (phase 0.11) | ui | [first-table](ui/first-table.md) |
| Catalog, schema and name on the screen, errors as they were given (phases 0.11 and 0.12) | ui | [table-names](ui/table-names.md) |
| Another program let in on one computer: credential, permissions, functions (phase 0.12) | ui | [programs](ui/programs.md) |
| The whole journey: first project, schedule and alerts, download (phase 0.11) | ui | [journey](ui/journey.md) |
| Resource governor | ops | [resources](ops/resources.md) |
| Backups and recovery | ops | [recovery](ops/recovery.md) |
| A copy in one file, and a project brought to another installation (phase 0.13) | ops | [moving](ops/moving.md) |
| Migrations and upgrades | ops | [upgrades](ops/upgrades.md) |
| Platforms and channels | distribution | [channels](distribution/channels.md) |
| Installer, version manager, adapters, offline | distribution | [install](distribution/install.md) |
| License, DCO, trademark | governance | [license](governance/license.md) |
| Zero telemetry | governance | [privacy](governance/privacy.md) |
| User documentation | governance | [docs](governance/docs.md) |
| Roadmap: phases, gates, post-MVP | — | [roadmap.md](roadmap.md) |
| Dependency policy and approved libraries | architecture | [dependencies](architecture/dependencies.md) |
| What host and executor rely on (informative) | contracts | [consumers](contracts/consumers.md) |
