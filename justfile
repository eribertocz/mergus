# Specification
spec-lint:
    python3 -I scripts/spec_tool.py lint

spec-index:
    python3 -I scripts/spec_tool.py index

spec-status:
    python3 -I scripts/spec_tool.py status

spec-check:
    python3 -I scripts/spec_tool.py check

spec-context +targets:
    python3 -I scripts/spec_tool.py context {{targets}}

spec-issue +rules:
    python3 -I scripts/spec_tool.py issue {{rules}}

# Rust
fmt:
    cargo fmt --all --check

clippy:
    cargo xtask clippy

unsafe:
    cargo xtask unsafe

missing-docs:
    cargo xtask missing-docs

test:
    cargo test --workspace --all-targets --locked

# The checks too slow for `check`; CI runs each as a job of its own. `--base <revision>` names
# the commit the change is compared with.
reproducible-build *args:
    cargo xtask reproducible-build {{args}}

mutation *args:
    cargo xtask mutation {{args}}

coverage *args:
    cargo xtask coverage {{args}}

benchmarks *args:
    cargo xtask benchmarks {{args}}

semver-checks:
    cargo xtask semver-checks

# The interface needs Node, the version of `ui/.node-version`. `ui` writes `ui/dist/`, which the
# next build of `mergus` embeds (MG-REQ-1436).
ui:
    cd ui && npm ci && npm run build

# The checks `ui` (MG-REQ-1438), whose tests need Chromium (`npx playwright install chromium`),
# and `ui-embedded`.
ui-check *args:
    cargo xtask ui {{args}}

ui-embedded *args:
    cargo xtask ui-embedded {{args}}

# Draws the pictures of the components again, to approve them in a pull request.
ui-pictures:
    cd ui && npm run build && npm run pictures

boundaries:
    cargo xtask check-boundaries

language:
    cargo xtask language

size:
    cargo xtask size

secrets:
    cargo xtask secrets

sql-concatenation:
    cargo xtask sql-concatenation

# Fails when a statement is not a value of `SqlText`, or a name or a literal is quoted outside
# the quoting module (MG-REQ-0151, MG-REQ-0152).
typed-sql:
    cargo xtask typed-sql

crate-docs:
    cargo xtask crate-docs

# Fails when a crate holds more than 10,000 lines of code (MG-REQ-0117).
crate-size:
    cargo xtask crate-size

# Fails when an entry point of the command API or of a contract has no example that runs
# (MG-REQ-0106).
doctests:
    cargo xtask doctests

# Fails when the error catalog of `crates/mergus-cli/errors/` is incomplete, or a code in the
# code has no file (MG-REQ-1335).
error-catalog:
    cargo xtask error-catalog

messages:
    cargo xtask messages

# Writes `locales/en/schema.ftl` from the descriptions of the schemas (MG-REQ-1318.1).
messages-generate:
    cargo xtask messages-generate

# Fails when a workflow grants a release write permission without being triggered only by a
# push of `v*` tags (MG-REQ-1715).
release-trigger:
    cargo xtask release-trigger

# The test levels of `tests/levels.toml` (MG-REQ-0105, MG-REQ-0157, MG-REQ-0158) and the
# nightly workflow (MG-REQ-0107).
test-levels:
    cargo xtask test-levels

property-tests:
    cargo xtask property-tests

fuzz-targets:
    cargo xtask fuzz-targets

nightly:
    cargo xtask nightly

cargo-deny:
    cargo deny check

# Contract types (MG-REQ-0202): write them from `schemas/`, or fail when they are out of date.
contracts-generate:
    cargo xtask contracts-generate

contracts-generated:
    cargo xtask contracts-generated

# Fails when a key of a project file does not document itself in its schema (MG-REQ-0385).
schema-documented:
    cargo xtask schema-documented

# Pull request guards (MG-REQ-1730). They judge a pull request against its base, so `check`
# never runs them (MG-REQ-1724).
scope *args:
    cargo xtask scope {{args}}

commit-format *args:
    cargo xtask commit-format {{args}}

session-identity *args:
    cargo xtask session-identity {{args}}

independent-review *args:
    cargo xtask independent-review {{args}}

issue-format *args:
    cargo xtask issue-format {{args}}

pr-format *args:
    cargo xtask pr-format {{args}}

repository-settings *args:
    cargo xtask repository-settings {{args}}

# Compares each schema the pull request changes in place with its text at the base (MG-REQ-0205).
contract-compatibility *args:
    cargo xtask contract-compatibility {{args}}

# Needs no network: with `--base <revision>` it compares the working tree with that revision.
deny-rules *args:
    cargo xtask deny-rules {{args}}

# Traceability report (MG-REQ-0165). `--issue-rules <IDs>` also fails when a listed behavior
# rule has no passing test.
traceability *args:
    cargo xtask traceability {{args}}

# What waits for the owner: pull requests to merge, `needs-owner` issues, releases to tag
# (MG-REQ-1713). Reads the GitHub REST API with `GITHUB_TOKEN`.
owner-queue:
    cargo xtask owner-queue

# Every blocking check that needs no GitHub API, in order (MG-REQ-0166). `cargo xtask ci`
# holds the list, so `check` and CI cannot drift.
ci:
    cargo xtask ci

check:
    cargo xtask ci
