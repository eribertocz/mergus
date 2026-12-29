---
id: roadmap
title: Phases to the MVP and after, with their gates
crate: none
phase: "0.1"
status: draft
depends_on: [governance-workflow]
---

# Roadmap

For the specifier, the release preparer and the owner. Implementers never read it.

Current phase: 0.10

Every rule belongs to a phase: the `phase` of its file, or its own `Phase`. `just spec-status`
prints every rule with its phase and state. The specifier files the issues of a phase with the
`create-issues` skill; a phase is released when all its gates pass.

## 1. Phases to the MVP

| Phase | Goal | Areas (files whose rules are due) | Usable result | Neighbors needed (MG-REQ-1750) | Target date |
|---|---|---|---|---|---|
| 0.1 | Foundations | kernel, architecture, contracts/overview, governance | Repository, CI guards, spec tool, ports, simulator skeleton, contract schemas | — | released |
| 0.2 | Read and plan | project (layout, TOML), run/plan, cli (commands, output, errors), contracts/events | `mergus validate`, `plan`, `ls`, `--json` | — | released |
| 0.3 | Extract | extract (sources, loads, source care), storage, contracts/adapter, security/secrets | Sources land in encrypted raw on DuckLake; resume works | — | released |
| 0.4 | Transform | model, run (stages, gates) | SQL and Python models run end to end into work | — | released |
| 0.5 | Test and publish | quality, publish, contracts (manifest, Menura catalog and inputs) | First verified publication with catalog validated by Menura; `init --demo` | 1.2.0, pinned (MG-REQ-0299) | released |
| 0.6 | Protect | security (PII, protection), extract/files | Files read into raw, PII handled at the door, gold gate, summaries | 1.3.0, pinned (MG-REQ-0299) | released |
| 0.7 | Operate | observability, environments, contracts/ops-tables | Run journal and `ops` tables, run report, quality metrics and profiles, audit log and `audit verify`, environments, withdrawn manifests, DuckLake locations in manifests (decision 0100), forced schema changes (decision 0102) | 1.2.0 (since 0.7.0) for `describe`/`explain` links | 2026-12-23 (freeze 2026-12-16) |
| 0.8 | Run unattended | run/scheduling, run/scheduler (decision 0131), environments/promotion, observability/insight (decision 0103) | `schedule`, triggers, freshness, retries and time limits; change classification; `diff`, `promote`, `rollback` (decision 0099); `status`, `lineage`, `audit --at`, alerts, model owners, `run status`, confirmations (decision 0102); release binaries with checksums, signatures and SBOM, and the README (decision 0108); release file names and SLSA provenance of the Ornis delivery contract C6 1.0 (decision 0138) | Menura 1.3.0 | released 2026-12-21 (`v0.8.0`) |
| 0.9 | Write step by step | model/steps, model/python, model/parameters, model/python-environment (decisions 0106, 0128, 0129); the command API and the split of `mergus-runtime` (decision 0111); architecture/test-levels (decision 0122); security/threat-model (decision 0120) | Models written as steps in one language per model: DuckDB SQL steps that Mergus writes in a `.sql` file, or Polars steps written as Python functions in a `.py` file, with helpers and `lib` (decision 0128); models of either language read each other; a Polars model fed and read by Arrow streams from DuckDB, with no handoff file, in a confined child process; stored intermediates in the raw store; typed run and project parameters, `$name` in SQL and arguments in Polars (decision 0129); step names; `preview` of any step on all rows; a Python environment with pinned Polars that Mergus creates and removes (`mergus python`); step operations (MG-REQ-0377); `dev`; dev environments with every raw row, masked; `partition_by` in DuckDB syntax and no syntax of Mergus's own (decision 0109); checks, secret references, durations, windows and delete columns in standard TOML and DuckDB syntax (decision 0110); every test level as a rule with a check, a nightly workflow and the reproducible build in CI (decision 0122); a versioned state and ops schema with ordered migrations, released-state fixtures read by every later version and the API checked against the last release (decision 0119); SQL text as a type, typed port failures, one module per concern and one version of each crate (decision 0121); the threat model (decision 0120); a simulator that models durability, enumerates crash points, uses every fault and the real adapter (decision 0123); the rest of the Ornis delivery contract C6 1.0: secrets read from a file (`{ file = "<path>" }`, with the table form of MG-REQ-1008), the release sheet with no `serve`, hence no image file yet, declared state places with a backup by stopped copy and its verification, `ornis-delivery check` in the release workflow, and the log lines of MG-REQ-1103 on standard error with `--json`, with `message` and C6's level words (decision 0138) | Menura 1.3.0; Ornis 0.1.0, for `ornis-delivery check` (C6 DLV-14.8), promised for 2026-12-23 | 2026-12-25 (freeze on 2026-12-25; decision 0140, moved up by MG-REQ-1790) |
| 0.10 | The base: one store of the company | model/pauta, run/raw-and-models, storage (catalogs, places, deletion), project (layout, names), model (sql, free-python, files, python-environment), extract/excel, extract/python, cli/languages, contracts/menura-program, security/programs, observability/insight (MG-REQ-1129), ui (api, build, host and the frame) (decisions 0132, 0144, 0171, 0173, 0176, 0187, 0189, 0200, 0201) | What a model is follows Pauta, tried with its conformance cases (MG-REQ-0600, MG-REQ-0607); one store with the schemas raw, intermediate and gold, in SQLite or in PostgreSQL, moved from one to the other without moving the data, and read by any program without Mergus; raw loaded first, each table alone, and models computed on complete raw and published together or not at all (MG-REQ-0753 to MG-REQ-0757, MG-REQ-0906); a project in four parts, code, warehouse, files and mergus; data enters by a connection, also written in Python; SQL held by two locks and models that are one function in Python, with the person's own Python (MG-REQ-0627), free as the Python of a connection, allowed once by a person in a project from elsewhere; lineage complete, partial or none; the company decides the encryption and how long versions are kept; only a person deletes a table of raw or gold; no change lost while a load reads (MG-REQ-0465); Excel files; publishing with no metrics (MG-REQ-0751) and Menura found or fetched (MG-REQ-0221); every text in English and Spanish; the server of `mergus ui`, its frame and its pieces, with no section yet | Pauta 1.0, copied at one commit; Menura 1.7.0 (MG-REQ-0299) | 2027-01-11 (freeze on 2027-01-11; longer than MG-REQ-1790 says, because its base was decided again on 2026-12-29, decision 0201) |
| 0.11 | The UI: see and load | ui (sections, lists, map, first-table, journey and the rest that 0.12 does not take), distribution/pypi, security/secrets (MG-REQ-1009) (decisions 0103, 0128, 0144, 0169, 0170, 0171, 0172, 0173, 0177) | `uvx mergus ui` from PyPI (MG-REQ-1632); home, runs followed live, incidents and settings; the visual map with column lineage and how far it can be trusted; secret values entered in the UI (MG-REQ-1009); one page for each model, that opens to look, and the tables stored as a tree (MG-REQ-1465, MG-REQ-1466); from a CSV or Excel file, a folder of them, or a PostgreSQL or DuckDB database to a published table (MG-REQ-1451, MG-REQ-1459); a project created, scheduled and its tables downloaded without a terminal (MG-REQ-1461 to MG-REQ-1463); the common number of a request (REQ-1.16 of #906, decision 0168) | Menura 1.7.0 (`describe`, `explain`, column lineage); no Ceyx version: Mergus ships `mergus ui` on its own, and mounting it in Ceyx waits for Ceyx 0.16.0, its host (owner, 2026-12-19) | 2027-01-16 (freeze on 2027-01-16) |
| 0.12 | The UI: change with confidence | ui/model-studio, ui/table-names, ui/programs, and the 0.12 rules of ui/integration, ui/experience and ui/sections (decisions 0128, 0129, 0144, 0171, 0173) | The code of a model written, run and published from its page (MG-REQ-1408, MG-REQ-1467), with the profile of its columns over all rows (MG-REQ-1454); models arranged from the map (MG-REQ-1468); who made and who changed each model (MG-REQ-1475, decision 0175); drafts that bring nothing into raw (MG-REQ-1483); inputs, columns and fields offered in the editor (MG-REQ-1429); environments compared, promoted and rolled back; time machine, impact radius, trust page and badges; another program let in on one computer (ui/programs, decision 0173), the files of the project read by the API, and the metrics a change affects (REQ-1.8, REQ-1.14, REQ-1.4 of #906, decision 0168) | The version of Menura that gives the model-dependencies contract, if there is one; 0.12 ships without it and says so (MG-REQ-1423.2) | 2027-01-21 (freeze on 2027-01-21) |
| 0.13 | Harden | security/identities, ops, distribution, cli/performance, governance/privacy, model/layout (decision 0109), storage (MG-REQ-0539, MG-REQ-0541); the UI included | Recovery, upgrades, signed channels, performance targets met; partitioned and sorted files chosen by the user; `describe --json` with state and `profile` (decision 0103); a keyed append-only audit log and a bounded Python child (decision 0120); several environments on one store, data that survives a power cut, the extensions inside the archive (decision 0173); a copy in one file with a password and a project brought to another installation, from the terminal and Settings (ops/moving, MG-REQ-1476, decision 0175); the data moved to another place; a store that exists connected | — | 2027-01-26 (freeze on 2027-01-26) |
| 0.14 | Connect and work as a team | extract/rest, project/tools, governance/docs, MCP adapter (MG-REQ-0290) (decisions 0103, 0106), project/extensions (decision 0107) | People who enter from another computer, in the browser, each with a user of their own (from 1.4; its rules are written before the phase starts); REST APIs, MySQL and SQLite sources (MG-REQ-0196.4), ADBC drivers, Avro files, declared DuckDB extensions with spatial functions, geometry columns and spatial files, `init --from`, project tools, branch environments and their cleanup, `diff` of a branch, `review`, completions, OpenTelemetry and OpenLineage exports, documentation site in English and Spanish kept in step (MG-REQ-1716, decision 0132), agent guide, MCP adapter; a set of changes tried without touching anything or received as a branch, tests of a model with a small example, a failure taken away to repair it, affected metrics in `review --json` (REQ-1.7, REQ-1.12, REQ-1.15, REQ-1.18, REQ-1.4 of #906, decision 0168) | — | 2027-01-31 (freeze on 2027-01-31) |
| 0.15 | Solid base | Written from the audits of the version (decision 0142) | The whole product audited by area and corrected: lineage exact down to the column, data quality, a data store that survives power cuts, corruption and full disks, security tried by attacks, maintainability; each area with a measurable goal, and the new features the owner chooses | — | 2027-02-05, tentative (freeze on 2027-02-05; decision 0142) |
| 0.16 | Premium | Written from the audits of the version (decision 0142) | The same for the UI and the visual lineage, speed and scale with large data, error messages, documentation, and the whole product tried as a new user | — | 2027-02-10, tentative (freeze on 2027-02-10; decision 0142) |
| **1.0** | **MVP** | No new rules | Release candidate becomes 1.0.0 | The pinned Menura 1.x release (`menura.*` names); no Ceyx version, as for 0.11 | 2027-02-15, tentative (freeze on 2027-02-15; decision 0142) |

The owner approved on 2026-12-26 and 27 these features, each with its rules written before its phase starts (decision 0192). Cleaning by click and what was special for predictions are out (decision 0200):

| Phase | Feature |
|---|---|
| 0.12 | A renamed column is asked about; checks offered in plain words; a summary of all columns; a draft that reads an earlier version (0194) |
| 0.13 | A notification on the computer when a run fails or is missed; backups that run by themselves |
| 0.14 | Rows that fail a check set aside to publish the rest; why a total changed |

## 2. Gates of every phase

A phase is released only when every gate passes in CI on `main`.

| Gate | Criterion |
|---|---|
| Traceability | Every `behavior` rule of the phase and earlier phases has a passing test (`just spec-status` shows `tested`) |
| Process | Every `process` rule of the phase has its check running or its review item in `review-pr` |
| Invariants | Every invariant due by this phase holds over 1,000 simulator seeds per pull request and in a 24-hour simulation campaign on the release branch before the release (MG-REQ-0198) |
| Determinism | Plans and manifests byte-identical across two runs with shuffled input order (MG-REQ-0005) |
| Compatibility | Every contract example validates; schema changes bump versions (MG-REQ-0205) |
| Speed | Pull request CI under ten minutes (MG-REQ-0166) |

## 3. Additional gates of 1.0

| Gate | Criterion |
|---|---|
| Completeness | Every rule with phase ≤ 0.16 is `tested`, `by check` or `by review`, none `pending` |
| Integral review | Every area of 0.15 and 0.16 meets its goal, and no blocking finding of an audit is open (decision 0142) |
| End to end | Nightly end-to-end suite green for seven consecutive days |
| Performance | Every target of `cli/performance.md` met on the reference machines |
| Security | Threat model reviewed; `doctor --security` clean on the reference deployment |
| Menura | CI matrix green against the pinned Menura release and the newest 1.x release, with `menura.*` contract names (MG-REQ-0217.2) |
| Distribution | Signed release published on every MVP channel; `uvx mergus init --demo` works on a clean machine |
| Documentation | Tutorials, guides, reference and explanations complete; examples run |

## 4. After the MVP, by priority

| Phase | Content |
|---|---|
| 1.1 | Mergus inside Ceyx (owner, 2026-12-22): the API of its pieces reached over `https` from the server of Ceyx alone, which proves each request with its signed statement (CON-22.3, CON-22.11), before Ceyx 0.17.0 (2027-03-04, an estimate); server-mode sandbox (MG-REQ-1051), `forget` (MG-REQ-1056); Mergus read from another machine by a program for a person, with the permissions of each person (REQ-1.1, REQ-1.2 of #906, decision 0168); the scheduler and that door as one service that Ornis starts, watches and stops, declared as `serve` in the release sheet with its image (decision 0173) |
| 1.2 | Iceberg and Delta adapters; levels B, C, C+; quality score; Nucifraga as a guest of the mini-host when there is no Ceyx (owner, 2026-12-23), on top of MG-REQ-1407: its pieces take the theme, the language and the size of Mergus, their requests go from the server of Mergus to that of Nucifraga alone, and signing a delicate change always opens at the address of Nucifraga, outside any frame. The screens and their code stay in Nucifraga; no AI inside Mergus (MG-REQ-0190); the proof of which installation asks, run and promote from the door, changes as a branch on a server, signals and opening of an address (REQ-1.9, REQ-1.11, REQ-1.12, REQ-1.13 of #906, decision 0168) |
| 1.3 | CDC sources; cloud secret managers; Airbyte declarative manifests; Python escape for REST |
| 1.4 | Editor extension; the rest of server mode: people who sign in with OIDC; administration from the door, and permissions by table and column (REQ-1.6, REQ-1.17 of #906, decision 0168) |
| 1.5 | ClickHouse adapter; triggers on other projects' publications; shared packages; languages other than English and Spanish |
| later | LTS channel; WinGet, Scoop, apt/rpm, conda-forge, Nix, Helm; browser playground |

Post-MVP items become rules with `Phase: 1.x` when the specifier details them.

## 5. External dependencies

The neighbors of Mergus (MG-REQ-1750) are Menura, which validates the catalog of every
publication (`contracts/menura-inputs.md`), and Ceyx, the host that mounts the UI
(`ui/integration.md`), and from 0.9 Ornis, whose `ornis-delivery check` the release workflow runs
(C6 DLV-14.8). The last release of each, read on a date, is in the hand-off
(MG-REQ-1751), never here: this file says what each version of Mergus needs, with its version and the date it is needed
by, because Ornis copies these needs to its dependency board (MG-REQ-1754).

Mergus is pinned to Menura 1.3.0, whose contracts are frozen at major version 1 (decisions
0053, 0058 and 0074, MG-REQ-0299). Every Menura need with a released version below is available
in that release; its schemas and license are vendored under `vendor/menura/1.3.0/`
(MG-REQ-0299.2). Menura has no prebuilt binaries: it is installed with `cargo install` from
the release tag (MG-REQ-0299.3).

| Need | From | Version | Affects |
|---|---|---|---|
| `validation_report` schema and CLI output | Menura | 1.2.0 (since 0.2.0) | Schema gate (MG-REQ-0232) |
| Official type mapping JSON, invalid examples, producer suite | Menura | 1.2.0 (since 0.2.0) | MG-REQ-0215, CI |
| Summary build SQL and time zone, from `integrity_checks` checks of kind `summary` (decision 0053) | Menura | 1.2.0 | MG-REQ-0237 |
| Coverage grain and base relation of each `summary` check (decision 0063) | Menura | 1.3.0 (integrity checks 1.5.0) | MG-REQ-0237, MG-REQ-0258.2 |
| Summary without catalog `source` does not reject the model; expression coverage; several grains | Menura | 1.2.0 (since 0.6.0) | Summaries |
| `catalog_state` consumed | Menura | 1.2.0 (since 0.6.0) | MG-REQ-0210, always emitted |
| Checks that fail to run are omitted | Menura | 0.7.0 | MG-REQ-0235 |
| `describe`, `explain`, column lineage | Menura | 0.7.0 | UI cross-navigation (phase 0.11) |
| `menura.*` contract names; former `semantic_compiler.*` names accepted through major version 1 | Menura | 1.2.0 | MG-REQ-0217 |
| `migrate` and its migration report with `producer.compiler_version`, the version check | Menura | 1.2.0 (migration report 1.0.0) | MG-REQ-0299.4 |
| Model-dependencies contract (metric → fields → tables, per user) | Menura | to be specified; 0.12 ships without it and says so | MG-REQ-1423.2 |
| Half-open validity with a sentinel, and "as of" joins (Menura VAL, decision 0053) | Menura | 1.2.0 | MG-REQ-0663 |
| ClickHouse dialect | Menura | 1.2.0 (since 1.1.0) | Level C |
| UI manifest and message protocol of the host; W3C tokens document | Ceyx | tokens published; manifest and messages by Ceyx 0.16.0, until then Mergus's 0.x documents | `ui/host.md` |
| Logical type for geometry columns | Menura | to be requested, wanted by phase 0.14 | MG-REQ-0381.2 |
| `ornis-delivery check`, the C6 1.0 delivery check (decision 0138) | Ornis | 0.2.2, pinned (MG-REQ-1630.1) | Release workflow |
| Host and executor specifications | Ecosystem | not scheduled | `contracts/consumers.md` |
