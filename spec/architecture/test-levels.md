---
id: architecture-test-levels
title: Each test level as a rule with a check, nightly runs and reproducible builds
crate: none
phase: "0.9"
status: draft
depends_on: [architecture-testing]
---

# Test levels

The table of `architecture/testing.md` section 1 lists the levels. A level counts only when a
rule below names it and a check fails without it. A check measures the level's result, such
as a score or a crash, not only that its files exist.

### MG-REQ-0157 · Property tests on every parser and serializer

Every parser and serializer of a project file, a contract document or a canonical form
(MG-REQ-0208) MUST have a `proptest` round-trip test: what it writes, it reads back equal.
Pull requests run 256 cases per test; the nightly run, 10,000. The `property-tests` check
fails on a parser or serializer listed in `tests/levels.toml` without such a test, and on a
public parsing function missing from that list.

- Kind: process
- Verify: check `property-tests`
- Decision: 0122

### MG-REQ-0158 · Fuzz targets on every external input

Every input Mergus reads from outside MUST have a `cargo-fuzz` target: project and user TOML
files, selectors, JSON on standard input and through MCP and HTTP, Arrow streams from the
Python child, and the documents of Menura. Each target keeps a versioned corpus under
`fuzz/corpus/<target>/`. The nightly run gives each target 10 minutes; an input that
crashes or panics is added to the corpus with a regression test that fails before its fix.

- Kind: process
- Verify: check `fuzz-targets`
- Decision: 0122

### MG-REQ-0159 · Mutation score floor

The crates of layers 0 to 2 (`architecture/boundaries.md`) and the code that publishes, which
is `mergus-catalog`, `mergus-publish` once it exists, and until then the modules `stage6` and
`publish` of `mergus-runtime`, MUST keep a `cargo-mutants` score of at least 80 % of
viable mutants caught, measured on the full set nightly on Linux; code that Linux does not
compile is left out. A pull request runs the mutants of
its diff; a mutant it leaves uncaught fails the pull request unless the body explains why
the mutant is equivalent.

- Kind: process
- Verify: check `mutation`
- Decision: 0122

### MG-REQ-0199 · Coverage with a ratchet

Every pull request MUST measure line and branch coverage of the workspace with
`cargo-llvm-cov`. The figures may not fall below those stored in `coverage.toml` on `main`;
when they rise by one point or more, the pull request raises the stored figures.

- Kind: process
- Verify: check `coverage`
- Decision: 0122

### MG-REQ-0105 · Snapshot and SQL logic levels exist

Plans, diagnostics, manifests, the catalog, CLI output and events MUST be compared with
`insta` snapshots, and transformations end to end with `sqllogictest` files under
`tests/slt/`, run through the public interface on every pull request.

- Kind: process
- Verify: check `test-levels`
- Decision: 0122

### MG-REQ-0106 · Entry points are documented by running examples

Every public function and trait of the command API of `mergus-runtime`, of `mergus-adapter`
and of `mergus-contracts` MUST have an example that runs as a doctest.

- Kind: process
- Verify: check `doctests`
- Decision: 0122

### MG-REQ-0107 · One nightly workflow

One workflow, `.github/workflows/nightly.yml`, MUST run on a daily `schedule:` and run the
full mutation set, every fuzz target, every differential pair, the end-to-end tests with
containers, the 10,000-case property tests and a simulation campaign of 100,000 seeds. A
release is not prepared while the last nightly run of its branch is red.

- Kind: process
- Verify: check `nightly`
- Decision: 0122

### MG-REQ-0108 · The reproducible build runs in CI

The `reproducible-build` check of MG-REQ-0113 MUST build the release binary twice, in two
different directories with two empty target directories, and compare the SHA-256 of both. It
runs on every pull request that changes `Cargo.lock`, `rust-toolchain.toml` or a build
script, and nightly.

- Kind: process
- Verify: check `reproducible-build`
- Decision: 0122

### MG-REQ-0109 · Benchmarks with a budget

Each target of `cli/performance.md` whose command exists MUST have a `divan` benchmark. The `benchmarks` check
fails when there is no benchmark to run, and when a benchmark is more than 10 % slower than
its baseline on `main`, measured on the same runner in the same job (MG-REQ-0181).

- Kind: process
- Verify: check `benchmarks`
- Decision: 0122
