# Hand-over

Where the specifier stopped (MG-REQ-1755). Rewritten whole at each release, in at most one
page. Read it with `AGENTS.md` and `.claude/lessons.md`. Rewritten on 2026-12-21, at the
release of 0.8.0.

## Released

- 0.8.0 (Run unattended): tag `v0.8.0` on `9989f39`, 2026-12-21, release pull request #823
  (merged as `bcc1b3b`). Campaign run 50675611418 green. Release workflow run 50913821234
  failed to link `aarch64-unknown-linux-musl` (outline atomics in `libdbus-sys`): 0.8.0 has
  no binaries. No 0.8.1: `main` holds 0.9 features (MG-REQ-1794). The fix is in #794;
  binaries ship with 0.9.0.
- Known issue: restoring an empty gold table fails (`read_at` returns an empty schema); fixed
  in 0.9 by #797.

## Next version

- 0.9: implementation 2026-12-22 to 12-25, freeze and tag 2026-12-26 (0.8 shipped a day
  early; dates moved up by one day, MG-REQ-1790, said on #783). 17 issues, milestone 0.9,
  two sessions at a time.
- #832 (#795) merged on 2026-12-21. #839 (#797) is `Verdict: ready`; its session
  (session_01MFyANQb6oMDPKzzSwtReSr) was merging main in at 23:30 UTC. When CI is green and
  clean on the new head: a new bare `Verdict: ready`, the merge link, then archive the session.
- First step: #794 (Ornis delivery, and the aarch64 link fix; Ornis 0.1.1 is tagged). Then, in pairs: #796 ‖ #798;
  #799 ‖ #802; #800 ‖ #803; #801 ‖ #804; #805 ‖ #806; #807. #808, #809, #810 likely move to
  0.10: decide on 12-23 with the owner.
- Risk: 15 issues in four days. Group, never cut (MG-REQ-1705).
- Later: 0.10 on 2026-12-31, 0.11 (second half of the UI, decision 0144) on 2027-01-05, 1.0 on
  2027-01-30; the roadmap has the rest.

## Neighbors (read on 2026-12-21)

- Board: https://github.com/eribertocz/ornis/issues/28. Request issue: #783.
- Ornis 0.1.1 (tag; no release object). Ornis 0.3.0 needs Mergus 0.9.0 (DEP-6).
- Menura 1.6.2 (2026-12-21); Mergus 0.9 pins 1.3.0.
- Ceyx 0.2.0; nothing needed before Ceyx 0.16.0.

## Open items

- Spec-defects: #721 (UI tokens, option 1; rules before the first UI issue of 0.10), #504
  (`--no-extract`), #496 (maintenance), #453 (suite run twice). None blocks 0.9.
- Needs-owner: #136, #140 (CI time for bundled DuckDB), #123 (`deny.toml` for duckdb), #773,
  #774 (not planned).
- Pull requests: #839, waiting for its update from main (above).
- Before the 0.9 tag: build every target of `release.yml` locally (aarch64 under QEMU) and
  give no merge link of a 0.10 pull request until the release run is green.
- Spec questions with no issue: a load whose source returns partial data or changes
  mid-extraction (#797 took option 2 for the simulation only); projects cannot be moved
  (absolute DuckLake `DATA_PATH`), for 0.11.

## Requests

- To Ornis (#783): every C6 1.0 and platform rule is answered there; nothing open.

## Owner decisions

- CI cache fix #837 (owner-authorized): `shared-key` carries the profile hash. Warm CI:
  Linux 6, macOS 7, Windows 13 minutes.
- Unit tests of models enter; the specifier recommends 0.9, inside #801 (preview of a step,
  MG-REQ-0689): rules under `model/` and `quality/tests`, test runner files added to #801.
  Design bar: engine-independent files in DuckDB-readable formats, real execution, per step,
  masked snapshot from real data, property assertions, incremental cases, DuckDB/Polars
  parity, order-insensitive diff naming step, row and column, `mergus test --json` that gates
  `promote`.
- 0.10 Map: clicking a node opens a side panel (code, contract, runs, freshness, quality,
  column lineage, masked preview), shareable URL, open in editor, edges with rows and time,
  focus and search, 1,000 nodes, keyboard and table alternative, EN/ES, CLI `--json` data
  only; modern: themes, minimap, auto layout, cards with sparklines, live, Ctrl+K, < 200 ms.
- After 1.0, to evaluate: `init --from-dbt` (candidate before 1.0), remote compute
  pushdown, learned drift monitoring (statistics only), consumer contracts. ML after 1.0.

## Decisions pending

- The version of model unit tests (0.9 recommended; the owner has not confirmed).
- v0.8.0 stays (no tag is deleted or reused; no 0.8.1, MG-REQ-1794). The specifier
  recommended the owner add a "No binaries for 0.8.0" note to the release; not confirmed.

## To verify

- The 0.9 release run builds every platform; release.yml is tested locally for each target first.
- The Windows Polars `sse3` CI failure; file an issue if it comes back.
- Rules `- Until: 0.9` in `model/python.md` and `model/engines.md` retire at the 0.9 close.
