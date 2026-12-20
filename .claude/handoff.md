# Specifier hand-off

Written by the `close-phase` skill at the end of phase 0.7. Read it with
`.claude/specifier.md` before anything else.

## How a session starts

Before any other work, read the last release, the release notes and the roadmap of each
neighbor (MG-REQ-1751), and rewrite the section below with the date. Menura:
`gh api repos/eribertocz/menura/releases`. Ceyx is public and not attached: its tags with
`git ls-remote --tags https://github.com/eribertocz/ceyx`, its notes in `spec/releases/` and
its roadmap in `spec/roadmap.md` of a shallow clone. Write versions only from what you read.

Then the platform (MG-REQ-1754): read every comment of the request issue #783 and answer there,
and read the board with `gh api repos/eribertocz/ornis/issues/28`. Act on every yellow or red
row in "What others need from `mergus`". Ornis is public: its tags are read with
`git ls-remote --tags https://github.com/eribertocz/ornis`, and its issues need it attached
(`add_repo`). A promised version or date that changes is said on
#783 the same day.

## Platform (read on 2026-12-19)

- #783: Ornis accepted `project.toml` and the 0.8, 0.9 and 0.10 plan (eribertocz/ornis#22,
  merged). The C6 logs are planned for 0.9 (decision 0138); answered.
- Board eribertocz/ornis#28, row DEP-6 (red): Ornis 0.3.0 needs Mergus 0.9.0 by about
  2027-02-12. The 0.9 date, 2026-12-27, is given in decision 0140.
- DEP-3: Mergus 0.9.0 needs Ornis 0.1.0 (`ornis-delivery`), promised for 2026-12-23, not
  released.

## Neighbors (read on 2026-12-20)

| Neighbor | Last release | What the next version of Mergus needs from it |
|---|---|---|
| Menura | 1.5.0 (2026-12-17): window metrics, rankings, stable ids, business metadata; DuckDB 2.0.1 | 0.8 and 0.9 need Menura 1.3.0, the pinned release (released). Menura's model-dependency contract exists since its 0.8.0: the plan of 0.10 checks whether it meets MG-REQ-1423 and picks the version |
| Ceyx | 0.2.0 (tag `v0.2.0`, 2026-12-18): sign-in and the frame, design tokens `ceyx.design_tokens` 1.0.0 | Nothing. The owner decided on 2026-12-19 that 0.10 ships `mergus ui` on its own, with the host protocol tested against a test host; mounting the UI in Ceyx waits for Ceyx 0.16.0 (its RDM-5.11, the host), not released and with no date. Ceyx has a request to Mergus on the host contracts (its P-4), written, not sent |

## After the 0.8 release (owner, 2026-12-19)

First issues once 0.8 is tagged, to free the shared runners (MG-REQ-0136):
- one integration test binary per crate instead of 139: test names unchanged, the biggest
  cut in compile and link time;
- the six matrix guards of `guards.yml` as one job. The owner changes the required check
  names in the same step, and the `repository-settings` guard follows.

## Released

- 0.7.0, phase 0.7 (Operate), tag `v0.7.0` on `c027948` (head of `release/0.7.0`), published
  as a pre-release on 2026-12-14. Release pull request #642, merged with a merge commit
  (`b682c12`).
- Simulation campaign: run 49116332781 on `c027948`, all five parts and the summary green.
- Contracts: `mergus_manifest` 1.3.0 and the new `mergus_run_report` 1.0.0.

## Next phase

Phase 0.8 (Run unattended), target 2026-12-22, freeze on 2026-12-22 (decision 0140). #790 (CI speed, MG-REQ-0136.9 of phase 0.8) belongs to 0.8 and merges before the release branch, because the `ci-duration` gate fails without it (`spec/roadmap.md`,
`Current phase: 0.8`). Its issues are filed (milestone 0.8); no implementer session is
running. Launch them in this order, one session per issue, a crate's issues one after the
other:

- Start now, no dependency, different crates: #656 (runtime, MG-REQ-1204), #661 (ops,
  MG-REQ-1121), #666 (release binaries, MG-REQ-1607, 1609; touches `.github/workflows/`, needs
  the owner's `owner-authorized` label), #687 (cli), #689 then #700 (catalog), #693
  (engine-duckdb), #707 (quality), #708 (ports), #710 (source).
- Runtime chain: #656, #657, #658, #659, then #665 (cli); #589 (its dependency #579 is merged),
  #590, #660; the audit fixes #688, #690, #691, then #709 (depends on #690).
- Ops chain: #661, #662, #663, #664 (also after #589 and #590), #594; #692 after #664.
- The audit of 2026-12-13 is planned by version: 0.8 fixes are the issues #687 to #693, #700
  and #707 to #710; 0.9 rules came with #701 to #706 and #711 (all merged) (decisions 0119 to 0124) and get
  their issues at the 0.9 `create-issues`; 0.11 holds MG-REQ-1062 to 1066 (threat-model gaps),
  MG-REQ-1353 and the rest of the upgrade rules.
- From 0.9 on, `close-phase` files the state-fixture issue of the released version
  (MG-REQ-1548).
- Phase 0.10: test the UI with the official Playwright image, Linux only; full suite nightly
  and at release, one smoke test per pull request if it fits MG-REQ-0166; image pinned by
  digest, version equal to the test package; run as `pwuser` with the seccomp profile, no
  secrets; never the base of the distributed image (MG-REQ-1608); the package needs approval
  in `deny.toml`. It covers MG-REQ-1426, 1408 and 1404.
- Phase 0.10: add UI rules for what `spec/ui/` lacks, aligned with Ceyx (the host): data
  visualization quality, motion, interface writing, contrast per color, user research. Ask
  the owner for read access to the Ceyx repository.
- Phase 0.10: #721 (UI tokens) is decided, option 1: pieces ask only for Ceyx token names;
  standalone, Mergus keeps its brand values (logo, `action`, typefaces) and takes Ceyx's state
  colors and chart palettes. Write the rules before the first UI issue.
- To analyze, no version yet: DuckPGQ (property graphs). Community extension, code not vetted
  by DuckDB. Tested on DuckDB 2.0.1: `MATCH` and shortest path work after
  `SET active_grammar_extensions`. `GRAPH_TABLE` queries would go in ordinary DuckDB steps;
  `CREATE PROPERTY GRAPH` in `graphs/*.sql`, created per run in an in-memory database; it
  writes only a small `__duckpgq_internal` table and copies no data. It needs a community
  trust tier in the extension allow list and an `upgrade --check` warning for projects that
  use it.
- Accipiter depends on Mergus releases (0.4.0 on 0.7.0). Answer external specifiers
  (session `session_01MFyANRxHoPUUhgojJFBhTp`) through a `spec-defect` issue and a comment
  there, so the owner can see it.

## Open items

- #575, #576, #577 (spec-defect, milestone 0.8): CI duration; checks `ci-duration` and
  `no-ossie-parser` named but not implemented. Known deviations of 0.6.0 and 0.7.0.
- #504 (spec-defect): `--no-extract`. Not yet specified.
- #496 (spec-defect): maintenance (expiry, compaction, cleanup). Not yet specified.
- #453 (spec-defect): implementers run the whole suite locally and again in CI. Unanswered.
- #136, #140 (needs-owner): CI time limits for the bundled DuckDB build.
- #123 (needs-owner): `deny.toml` exceptions for the duckdb crate.
- Notes with no issue yet: `mergus plan` prints no MG-REQ-0639.4 line; Python leaves
  `__pycache__` beside a `.py` model and the next run refuses it with `MG-0302`; the Windows
  ACL of MG-REQ-1053.2.

## Decisions pending

- Whether to file an issue for the Windows CI failure in the Polars CPU check
  (`RuntimeError: unknown feature flag: 'sse3'`, `polars/_cpu_check.py`), seen on #695 and
  #704; each went green on a rerun.

## Lessons

- macOS jobs are cancelled after 15 minutes with no runner assigned (#703, #706, `main` runs
  49327848404 and 49328115228); a rerun does not help. It is GitHub runner availability or
  the minutes quota, not the change: say so to the owner and give the link of a
  specification pull request that is otherwise green.
- Every merge of a specification pull request makes the others conflict in `spec/roadmap.md`
  and `spec/RULES.md`. Merge `main` into each open spec branch at once: take `main`'s
  generated files, add this branch's text to `main`'s roadmap row, run `spec_tool.py index`,
  `lint` and `check`.
- A retired rule keeps its `Kind` and `Verify` lines with `- Status: retired`; `Verify` takes
  one check only; each area has its ID range (architecture 0100 to 0199).
- Two pull requests that each pass CI can break `main` when merged together. After merging
  pull requests in parallel, check `main` CI and fix it at once.
- Before giving a release merge link, merge `main` into the release branch, regenerate
  `Cargo.lock` and check `cargo metadata --locked`.
- The auto-mode classifier can deny an implementer's commit or push. Never route around it
  (MG-REQ-0015): ask the owner.
- Windows fails tests that compare paths as strings or join `/`-separated paths.
- A spec change an implementer needs must merge before the implementer is told to go on.
- Decision 0128 (2026-12-16, #733) changes phase 0.9 and 0.10 before their issues exist: one
  language per model, Polars models as Python functions, streamed handoff, confined child,
  stored intermediates in the raw store, quick actions, preset functions, secrets from the UI.
  The 0.9 `create-issues` reads `model/steps.md`, `model/python.md` and `model/engines.md` as
  they are now. Decision 0129 (#735) adds typed parameters (`model/parameters.md`, 0.9)
  and preset functions in DuckDB and Polars (`model/presets.md`, 0.10). Open finding, not filed: sums of floating-point columns differ in their last
  digits between runs in DuckDB and Polars (against MG-REQ-0149); ask the owner before filing.
- Decision 0131 (2026-12-16) specifies scheduling in full (`run/scheduling.md`,
  `run/scheduler.md`); #589 and #590 start only after its pull request merges, and #589 also
  covers MG-REQ-0748 to MG-REQ-0750. Decision 0132: English and Spanish for people from phase
  0.10 (`cli/languages.md`), documentation in both languages in 0.12 (MG-REQ-1716); each
  module answers in the language the caller asks, English by default, and the host translates
  nothing; the owner wants the same in Ceyx, Menura and Accipiter.
- Phase 0.12, spatial: decide on GeoPolars (announced 2026-12-15, pola.rs/posts/announcing-geopolars;
  first release, package `geopolars`, next Polars as the extra `polars[geo]`). Geometries are
  GeoArrow, so they could cross the DuckDB–Polars stream of MG-REQ-0679 unchanged; GeoParquet
  I/O; needs GEOS and PROJ in the confined child (MG-REQ-0688) and `polars[geo]` among the
  imports of MG-REQ-0687. Spatial joins were still upcoming: check them before specifying.
