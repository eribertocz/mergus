# 0112 · World-class audit of 2026-12-14: verdict, findings and the versions that fix them

- Status: accepted
- Date: 2026-12-14
- Context for: the whole specification and code at `main` 380f549 (workspace 0.6.0,
  release 0.7.0 pending), roadmap phases 0.8 to 0.12

## Context
The owner mandated an audit against the best software in the world of the category, not
against a good project. Method: five independent read-only passes (specification; correctness
and security; crash safety and simulation; tests, performance, contracts and documentation;
practice of the reference projects), each finding with reproducible evidence, then an
adversarial pass by the specification author that re-read the cited lines and dropped what
did not hold. Names of reference projects are kept out of the repository (owner's rule).

Measured here: `cargo xtask clippy` exit 0 (6 min 28 s); `cargo deny check` "advisories ok,
bans ok, licenses ok, sources ok". Not run here: the full `cargo test --workspace`; it stopped
with "No space left on device" in the session's disk allowance. CI on `main` runs it on
Linux, macOS and Windows and is green; that result is used instead.

## Verdict
Not world-class today. The foundations are above a good professional project: zero `unsafe`,
`unwrap`, `expect` and `panic!` outside tests, enforced by lints in 18 of 18 crates; every
world access behind ports; deterministic simulation with seed replay and shrinking that
already found a real race. What prevents world-class:
1. The release gates measure presence, not truth: "by check" and "by review" are labels, a
   benchmark job passes with no benchmark, a rule counts as tested with a missing test.
2. Eight of the eleven test levels the specification promises do not exist: no property
   tests, fuzzing, mutation testing, coverage, benchmarks, scale tests or nightly runs.
3. Durability is unproven: the simulator's storage never loses or tears a write, and two
   reads hold whole tables in memory.
4. Security has no threat model; raw keys sit next to the data and model output and row
   samples are kept in plain text; a quality expression can read local files.
5. Nothing tests that a release reads the state an earlier release wrote.

## Threshold table

| Bar | Result | Evidence |
|---|---|---|
| Invalid states unrepresentable; no panic from external input; errors typed and coded | partial | 0 panicking calls outside tests (`Cargo.toml:24-29`); 64 Arrow downcasts that panic on an altered raw schema (`mergus-runtime/src/chunk_rows.rs:265-274`); 92 `PortError::Failed(String)` mapped to "internal error" (`mergus-cli/src/work.rs:239-241`) |
| Line and branch coverage in CI with a floor | fail | no `llvm-cov` or `tarpaulin` in `.github/` |
| Property tests on parsers, serializers, planner, invariants | fail | no `proptest` or `quickcheck` in any `Cargo.toml` |
| Fuzzing on a schedule, versioned corpus | fail | no `fuzz/` directory; no `schedule:` in any workflow |
| Mutation testing with a floor | fail | no `cargo-mutants` configuration or job |
| Miri, sanitizers, loom where FFI or shared state exists | fail | bundled C++ DuckDB in process (`mergus-ports/Cargo.toml:24`); no sanitizer job |
| Benchmarks with a regression budget; 10x and 100x load; bounded memory | fail | `benchmarks` job exits 0 with no target (`.github/workflows/ci.yml:253-276`); largest data test 100,000 rows (`mergus-adapter-ducklake/tests/real.rs:145`); AUD-04 |
| Same bytes on every platform | pass, narrow | golden compared on 3 OSes (`mergus-runtime/tests/invariants/determinism.rs:1-30`), on a 3-model fixture of 3 to 5 rows |
| Threat model; no secret in history; no advisory; reproducible build; signed releases | fail | no threat model document; history clean (1,155 commits searched); `cargo deny` clean; reproducible-build check not in CI (`xtask/src/ci.rs`); every release has `"assets": []` |
| Minimal surface; breaking-change detection; deprecation policy; compatibility with released versions | partial | schema-diff guard (`xtask/src/guards/contract_compatibility.rs`); policy MG-REQ-1546 contradicts MG-REQ-1796; no test against documents of released versions |
| Size and single responsibility with zero exceptions; no duplication; no dead code | fail | 3 files over 400 lines; `mergus-runtime` 18,158 and `mergus-cli` 14,817 lines (decision 0111); civil-date code in 7 places; 4 identifier-quoting functions |
| Install and first result under 5 minutes; logs, metrics, traces; automated releases | fail | no root README; no release artifact; no OpenTelemetry code although `mergus-ops/src/lib.rs:1` claims it |
| Every public item documented with examples that run as tests | partial | `missing_docs` denied; 0 doctests across about 1,600 `pub` items |

## Scores

| Dimension | Score | Why |
|---|---|---|
| Correctness | 6 | panic-free by lint; silent row loss on NULL keys (AUD-08) and lost work under concurrency (AUD-07) |
| Test depth (coverage, property, fuzz, mutation) | 2 | 1,067 example tests and rule traceability; every depth technique absent |
| Crash safety and simulation | 5 | real code under a seeded simulator with shrinking; storage model without durability, sampled crash points, faults not wired (AUD-11) |
| Performance and scale | 2 | no benchmark, no scale test, O(table) reads (AUD-03, AUD-04) |
| Determinism | 7 | cross-OS golden and shuffled-input gate; small fixture |
| Security | 4 | strong secret door and bound parameters; no threat model, keys beside data, expression sandbox gap (AUD-05, AUD-06) |
| Contracts and compatibility | 5 | versioned schemas with a diff guard; no cross-version tests, contradictory deprecation (AUD-12, AUD-13) |
| Maintainability | 6 | lints, ports and small functions (median 11 lines); two oversized crates, duplication |
| Operability and documentation | 2 | no README, no binaries, no telemetry export, no doctests |
| Specification | 6 | 609 precise rules, 298 of 299 due tests exist; gates that do not verify, 135 process rules |

## Findings
Severity: blocker, critical, high, medium, low. Effort: S (days), M (a week), L (weeks).
Layer: S specification, C code against specification, B both against the bar.

| ID | Layer | Dimension | Sev | Evidence | Impact | Root cause | Fix | Effort |
|---|---|---|---|---|---|---|---|---|
| AUD-01 | S | Gates | critical | `scripts/spec_tool.py:212` prints "by " + the Verify kind whatever the name; 10 due rules name checks that do not exist (0166, 0181, 0231, 1105 enforced by nothing); 33 of 42 due review rules have no checklist line (`.claude/skills/review-pr/SKILL.md:21`); MG-REQ-0912 shows tested with no such test; MG-REQ-0253.4 requires `schemas/mergus_manifest/v1/latest.schema.json`, which does not exist | Six releases passed gates that could not fail | Status from grep, not from resolution | `spec_tool` resolves every check to an xtask command or CI job, every review item to a checklist line, every test to its exact name, and fails otherwise | M |
| AUD-02 | S+B | Test depth | critical | `spec/architecture/testing.md:14-28` promises property tests, snapshots, sqllogictest, mutation, fuzzing, benchmarks, nextest, containers; none exists; no workflow has `schedule:` | Defects in parsers and edge cases are unfound; "nightly" gates have no vehicle | The level table has no rule IDs or phases | Each level becomes a rule with a phase and a check; one nightly workflow | L |
| AUD-03 | C | Performance | critical | `ci.yml:253-276` `benchmarks` echoes "No benchmark yet" and exits 0; `bench/README.md` cited by `cli/performance.md:13` does not exist; MG-REQ-1105 (phase 0.7) measures an undefined "reference benchmark run" | Regressions invisible; performance claims without evidence | Benchmarks deferred while the check reports green | Benchmark harness with a budget that fails CI; define the reference run | M |
| AUD-04 | C | Performance | blocker | `mergus-adapter-ducklake/src/adapter.rs:287-306` reads a whole version into a `Vec` before returning a stream; `mergus-runtime/src/chunk_rows.rs:49-55` concatenates the whole change history, called at `chunk_load.rs:137,235,328,370` | Memory O(table) per read; every load re-reads all history: quadratic over the project's life; 1M entities x 60 partitions is out of reach | Filtering in Rust instead of SQL | Stream from DuckDB; push predicates into SQL; never concatenate | M |
| AUD-05 | S+C | Security | critical | `spec/storage/raw.md:78-80` keeps per-file keys in the catalog; `mergus-runtime/tests/encryption.rs:283-288` reads them by attaching the file with no credential; candidates `result.arrow` in plain Arrow (`mergus-runtime/src/run/candidate.rs:14,23,135`); `ops.duckdb` unencrypted with up to 100 failing rows per test (`mergus-ops/src/store.rs:46`, `tables.rs:224`); no file modes except `private.rs:20` | With the local profile, disk access reads all of raw and samples of gold | No threat model; keys beside data | Threat model; key-encryption key from the keychain; restrictive modes; candidates and ops encrypted or removed | L |
| AUD-06 | C | Security | high | `mergus-quality/src/expr.rs:10-24` rejects only clock functions; the walk at 145-188 ignores table functions; the text is spliced at line 42; external access stays on in the run session (`mergus-engine-duckdb/src/segment.rs:127-137`) | `expr('(SELECT count(*) FROM read_text(...)) > 0')` or `getenv(...)` reads files and secrets one answer at a time | Model SQL and check SQL validated differently | Apply MG-REQ-0374 to expressions; lock the session: external access off, configuration locked | S |
| AUD-07 | S+C | Correctness | high | `mergus-runtime/src/run/work_zone.rs:36-45` deletes every run directory at start; `candidate.rs:103-110` prunes incomplete candidates; MG-REQ-0503.1 requires it while MG-REQ-0147 assumes concurrent runs | A second run deletes the first run's scratch and candidates mid-use | Contradiction; no per-run liveness lock | Lock per run; delete only directories whose lock is free | S |
| AUD-08 | C | Correctness | high | `mergus-source/src/read.rs:212-236` pages with `WHERE key > ? ORDER BY key LIMIT ?`; no NULL check | Rows with a NULL key are skipped silently on tables larger than one chunk; the load reports success | Keyset paging assumes non-NULL keys | Refuse NULL keys with a typed error before the first chunk | S |
| AUD-09 | C | Crash safety | high | `mergus-cli/src/run.rs:169-183` keeps the idempotency record only after the command; `tests/idempotency.rs:161-173` shows the effect stays and the record is absent after a crash | A retry with the same key publishes again: at-most-once while the record exists, not exactly-once (MG-REQ-1313) | No durable intent record | Write the claim with the run id before running; on a dead claim, reconcile from the catalog | M |
| AUD-10 | C | Crash safety | high | rename succeeds then directory fsync fails and is reported as failure (`mergus-ports/src/real/file_system.rs:101-107`, `mergus-catalog/src/pointer.rs:200-201`); `BufWriter` dropped without `flush()?` (`mergus-runtime/src/run/copy.rs:54-55`); journal never fsynced and rejected whole on a torn line (`mergus-ops/src/journal.rs:137-139`, `load.rs:39-44`) | False failure then duplicate publication; a truncated candidate reused by fingerprint; a crashed run's journal unloadable | Uncertain outcomes treated as failures; swallowed errors | Re-read the pointer on error; explicit flush and checksum; ignore a torn last line; fsync at stage ends | S |
| AUD-11 | B | Simulation | critical | `mergus-sim/src/file_system.rs:56-85` stores every write at once; `crash.rs:76-90` only refuses later calls; crash points `pick % 40` (`tests/invariants/pointer.rs:72`) and `% 24` (`failures.rs:71`); source, object-store, network and clock faults unused in runtime tests; gold is a model (`tests/invariants/lake.rs`); crash and concurrency never combined (`writers.rs:94`); seeds 0..999 on every PR (`xtask/src/simulation.rs:26`); campaign in debug builds at about 65 seeds per second with wall time labeled simulated; INV-02 untested; INV-09 not in the campaign | Power-loss safety unproven; late stage-6 crash points rarely hit; the real adapter's commit untested under faults | Storage model without a volatile and durable split; scenarios siloed | Page-cache model with torn writes and ENOSPC; enumerate crash points; wire every fault; real-adapter campaign; vary PR seeds; release builds | L |
| AUD-12 | S+C | Compatibility | critical | upgrade rules MG-REQ-1541..1546 are phase 0.11 while six releases ship state; ops tables use `CREATE TABLE IF NOT EXISTS` with no schema version (`mergus-ops/src/tables.rs:268`); no document of a released version is replayed; `contracts/adapter.md:12-14` claims semver checks that run nowhere | The first column change silently breaks existing ops databases and old manifests | Compatibility judged on schema text only | Versioned ops schema with ordered migrations; fixtures of each released version read by HEAD; semver check in CI | M |
| AUD-13 | S | Contracts | high | MG-REQ-1546 lets a deprecated option be removed after two minors and six months (`ops/upgrades.md:56-62`); MG-REQ-1796 allows breaking changes only in a major | Two incompatible promises to users | Rules written in different phases | Removal only in a major; deprecation warnings until then | S |
| AUD-14 | S | Specification | high | live rules apply retired MG-REQ-0614 and MG-REQ-0617 "until phase 0.9" (`model/engines.md:64,100`, `project/layout.md:100,149`) while their statements are gone | Behavior of phase 0.8 rests on deleted text | Retirement before replacement | Move the text into the live rules | S |
| AUD-15 | B | Security | high | the SQL check sees only `format!`/`write!`/`concat!` starting with 11 keywords (`xtask/src/content/sql.rs:7-13`); 7 formatted sites unseen (for example `mergus-engine-duckdb/src/segment.rs:137,282,285`); about 43 `push_str` fragments invisible; 4 quoting functions (`mergus-ports/src/quote.rs:6`, `mergus-quality/src/query/mod.rs:197`, `mergus-source/src/index.rs:218`, `mergus-ports/src/session.rs:146`) while `quote.rs:3` says one | Safety by convention: a regression passes CI | No typed SQL builder | `Ident` and `SqlFragment` types so only quoted or constant text enters a statement; one quoting module | L |
| AUD-16 | C | Security | high | `cargo xtask reproducible-build` is not in `xtask/src/ci.rs` nor in any workflow, and builds twice in the same path (`xtask/src/reproducible.rs`); MG-REQ-0113 is phase 0.1 | A due rule enforced by nothing | Expensive bundled C++ build | Nightly build in two paths with `SOURCE_DATE_EPOCH`, compared byte for byte | S |
| AUD-17 | C | Operability | high | releases v0.1.0..v0.6.0 have `"assets": []` | No installable, signed or checked artifact | Distribution deferred | Planned: #666 (MG-REQ-1607, 1609) | M |
| AUD-18 | C | Operability | high | no root README; no install or demo section in `crates/mergus-cli/README.md` | First result undocumented | Docs deferred | Planned: #666 | S |
| AUD-19 | C | Correctness | medium | 92 `PortError::Failed(String)`; network, permission and disk failures become MG-1304 "internal error" (`mergus-cli/src/work.rs:239-241`, `polars.rs:73-75`); 87 `map_err(... to_string())` | Failures not actionable; "internal" for user faults | Stringly port error | Typed port failure kinds with codes | M |
| AUD-20 | C | Correctness | medium | `mergus-runtime/src/run/limits.rs:108-121` checks time only between steps; Python has no deadline (`mergus-ports/src/real/python.rs:138-178`) | One long statement or a hung source passes `--max-wall-time` without limit (MG-REQ-0718) | Cooperative limit only | Watchdog that sets the cancel token at the deadline | S |
| AUD-21 | C | Security | medium | `mergus-ops/src/audit.rs:89-115` rereads and rewrites the whole log on each append with `from_utf8_lossy`; lock wait without timeout (83-88); unkeyed SHA-256 chain | Old bytes silently rewritten; O(n) appends; a held lock hangs a run; anyone with write access rebuilds the chain | Rewrite-on-append | Real append with fsync; never re-encode; bounded wait; keyed or anchored chain head | M |
| AUD-22 | C | Security | medium | a duplicate key value enters `HistoryRepeatedKey` (`mergus-engine-duckdb/src/history_apply.rs:261-270`); Polars and DuckDB messages relayed into the journal "exactly as emitted" (`mergus-ops/src/journal.rs:18`) | Row values, possibly PII, in plain journals (MG-REQ-1103) | Free-text messages | Name the column, never the value; scrub engine text | S |
| AUD-23 | C | Security | medium | Python child: no timeout, unbounded `read_to_end` (`python.rs:152-236`), grandchildren survive (comment at 169-170) | Memory exhaustion and orphan processes from user code | MVP scope | Process group, capped buffers, rlimits | M |
| AUD-24 | C | Maintainability | medium | civil-date code in 7 places (`mergus-catalog/src/time.rs:52`, `mergus-cli/src/time.rs:40`, `mergus-ops/src/time.rs:31`, `mergus-menura/src/period.rs:225`, `mergus-plan/src/period.rs:178,189`, `mergus-source/src/temporal.rs:212`); two JSON Schema validators; 26 crates in two versions including `sha2` 0.10 and 0.11 while `deny.toml:48` only warns | A fix lands in one copy; two SHA-256 implementations in the trust path | No shared module | One time module in layer 0; one validator; `multiple-versions = "deny"` | S |
| AUD-25 | C | Concurrency | medium | pointer lock exhaustion after about 2 s returns `PortError::Failed` (`mergus-catalog/src/pointer.rs:203-216`) | The losing writer may not end with exit code 4 (MG-REQ-0147) | Wrong error kind | Map it to the conflict error | S |
| AUD-26 | B | Documentation | medium | 0 doctests (`grep '///\s*```' crates/*/src` finds none); coverage not measured | Examples cannot drift-check; untested code unknown | Not adopted | Doctests on entry points; coverage with a ratchet | M |
| AUD-27 | C | Operability | medium | `mergus-ops/src/lib.rs:1` claims OpenTelemetry and OpenLineage; none in code; logging is a custom writer | The crate description overstates; no traces or metrics | Phased | Correct the description; keep `run_id` in trace-id form | S |
| AUD-28 | S | Process | medium | 135 process rules of 609; duplicates on one subject (1711/1739, 1712/1715/1603, 1720/1727/1738, 0013/0014/1707/1723/1731, 1742/1748); `xtask` 14,714 lines against about 66,000 lines of product `src/` | Process costs more than the missing test levels would | Process added before test depth | Merge about 15 duplicates; move effort to AUD-02 | S |
| AUD-29 | C | Concurrency | low | `lock_pending` returns None for object stores (`mergus-catalog/src/pending.rs:181-183`); pointer and pending records rely on `flock` | Latent loss of restored rows on object stores; locks may not exclude on network file systems | OS locks as the only fence | Leases with fencing tokens before object stores ship | M |
| AUD-30 | C | Correctness | low | symlinks not resolved before the outside-project check (`mergus-runtime/src/raw_open.rs:200-233`, MG-REQ-0515.2); file resume trusts whole-second mtime (`file_resume.rs:81,92-95`); no `overflow-checks` in release and no `indexing_slicing` lint (`Cargo.toml:22-47`) | Key-bearing catalog inside the project through a link; stale data on unchanged mtime | Lexical checks; lint gaps | Canonicalize; content hash; lints and overflow checks | S |

## Design-level defects
Separated from local defects because each needs a decision, not a patch:
- D1, gates that verify presence (AUD-01, AUD-03): the release process trusts labels.
- D2, a storage model without durability (AUD-10, AUD-11): crash safety is proven against a
  file system that cannot lose data.
- D3, keys beside data and no threat model (AUD-05, AUD-21): encryption at rest protects
  nothing against disk access on the local profile.
- D4, SQL safety by convention (AUD-06, AUD-15): no type makes an unquoted value impossible.
- D5, whole-table materialization (AUD-04): memory grows with data, not with batch size.
- D6, unversioned state (AUD-12): every release since 0.3 writes state no test reads back.
- D7, logic in the edges and an oversized runtime: decision 0111 (pull request #674).

## What meets the bar and must be preserved
- Zero `unsafe`, `unwrap`, `expect`, `panic!` outside tests, by lints in 18 of 18 crates.
- Ports for every world access, enforced by `clippy.toml` disallowed methods; the Python child
  gets a cleared environment and runs isolated (`mergus-security/src/python.rs:41-53`).
- Bound parameters at every site reviewed, including ATTACH paths and source URIs
  (`mergus-ports/src/real/database.rs:258,289`, `mergus-ports/src/database.rs:361`); TLS
  `verify-full`; signed extensions with autoload off.
- Seed replay and delta-debugging shrink (`mergus-sim/src/simulation.rs:150-191`); a 24-hour
  release campaign that found a real INV-08 race (seed 4759261454600131373, now a test).
- Contract versioning guarded by a schema-diff classifier; CI on three operating systems with
  SHA-pinned actions; `cargo deny` clean; 298 of 299 due test-verified rules have tests.

## Decision: versions that fix the findings
Blockers and criticals first, no contract broken (MG-REQ-1796), structural changes later
with a migration note. Fixes of existing rules may land during a freeze (MG-REQ-1793).

| Version | Findings | Acceptance criterion | Test that proves it | Before / after |
|---|---|---|---|---|
| 0.8 (fixes) | AUD-06, AUD-07, AUD-08, AUD-09, AUD-10, AUD-20, AUD-22, AUD-25, AUD-30 (symlink) | each failure scenario of the table reproduced by a test that fails before the fix | one regression test per finding, named after its rule | 9 open defects / 0 |
| 0.8 (specification) | AUD-01, AUD-13, AUD-14 | `spec_tool check` fails on an unresolved check, review item or test name | `spec_tool` self-tests with a failing fixture each | 10 + 33 + 1 unresolved / 0 |
| 0.8 (planned) | AUD-17, AUD-18 | #666 | release assets present | 0 assets / binaries, SHA256SUMS, SBOM |
| 0.9 | AUD-02, AUD-03 (harness), AUD-04, AUD-11, AUD-12, AUD-15, AUD-16, AUD-19, AUD-24, AUD-26, AUD-28 | test levels as rules with checks; nightly workflow; benchmark budget fails CI; streaming reads; simulator with torn writes and enumerated crash points; ops schema version and cross-version fixtures | `crate-size`, coverage floor, fuzz, mutation and benchmark jobs; peak memory of a 10-million-row load bounded by batch size | 0 of 8 levels / 8; O(table) / O(batch) memory |
| 0.9 (specification) | AUD-05 threat model, AUD-21 design | threat model document with assets, trust boundaries and a table mapping every finding | review item `threat-model` | none / written |
| 0.11 | AUD-03 (scale 1M x 60 and 10x), AUD-05 (key-encryption key, encrypted candidates and ops), AUD-21 (append-only keyed chain), AUD-23, AUD-29 | targets of `cli/performance.md` met; disk access without the keychain reads no raw or sample | scale job with a memory ceiling; encryption test reading files without the key | not measured / measured |
| 0.12 | AUD-27 (telemetry export) | OpenTelemetry traces with `run_id` as trace id | export test | none / exported |

AUD-29 lands before any object-store backend ships.

## Issues filed
The owner asked that every finding be fixed, in a planned version, through issues.

| Issue | Kind | Findings | Version |
|---|---|---|---|
| #675 | spec-defect | AUD-01 | 0.8 |
| #676 | spec-defect | AUD-13, AUD-14 | 0.8 |
| #677 | spec-defect | AUD-06 | 0.8 |
| #678 | spec-defect | AUD-07 | 0.8 |
| #679 | spec-defect | AUD-08 | 0.8 |
| #687 | impl, `mergus-cli` | AUD-09 (MG-REQ-1313) | 0.8 |
| #688 | impl, `mergus-runtime` | AUD-20 (MG-REQ-0718) | 0.8 |
| #689 | impl, `mergus-catalog` | AUD-25, AUD-10 (MG-REQ-0147) | 0.8 |
| #690 | impl, `mergus-runtime` | AUD-10 (MG-REQ-0707) | 0.8 |
| #691 | impl, `mergus-runtime` | AUD-30 (MG-REQ-0515) | 0.8 |
| #692 | impl, `mergus-ops` | AUD-10 (MG-REQ-1102) | 0.8 |
| #693 | impl, `mergus-engine-duckdb` | AUD-22 (MG-REQ-1103) | 0.8 |
| #666 | impl (filed before) | AUD-17, AUD-18 | 0.8 |
| #680 | spec-defect | AUD-02, AUD-03, AUD-16, AUD-26 | 0.9 |
| #681 | spec-defect | AUD-11 | 0.9 |
| #682 | spec-defect | AUD-04 (and the scale target of 0.11) | 0.9 |
| #683 | spec-defect | AUD-12 | 0.9 |
| #684 | spec-defect | AUD-15, AUD-19, AUD-24 | 0.9 |
| #685 | spec-defect | AUD-05, AUD-21, AUD-23 | 0.9 and 0.11 |
| #686 | spec-defect | AUD-28 | 0.9 |
| #673 | spec-defect (pull request #674) | D7 | 0.9 |

AUD-27 is corrected with #680's documentation work and exported in 0.12; AUD-29 with #685
before any object-store backend ships. Implementation issues of the spec-defects are filed
when their rules merge, in the versions above.
