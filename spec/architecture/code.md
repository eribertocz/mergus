---
id: architecture-code
title: Code rules beyond the kernel
crate: none
phase: "0.1"
status: draft
depends_on: [kernel]
---

# Code rules

The kernel already forbids panics, `unsafe` in general, untyped errors and oversized
functions. This file adds the rules specific to how crates are written.

### MG-REQ-0170 · Unsafe only in FFI crates

`#![forbid(unsafe_code)]` MUST be set in every crate except those binding foreign code
(DuckDB, Polars, Python) and `mergus-confinement`, which calls the operating system. There,
each `unsafe` block MUST carry a `// SAFETY:` comment and a test.

- Kind: process
- Verify: check `unsafe`

### MG-REQ-0171 · Error types

Library crates MUST define errors with `thiserror`. `anyhow` MAY be used only in
`mergus-cli` and `xtask`. Invariant assertions are the only allowed panics, and they are
listed in `architecture/invariants.md`.

- Kind: process
- Verify: check `clippy`

### MG-REQ-0172 · Logging through ops

Logs and traces MUST use `tracing` and be configured only by `mergus-ops`. Crates MUST NOT
print to standard output or standard error, except `mergus-cli`.

- Kind: process
- Verify: check `clippy`

### MG-REQ-0173 · Names state intent

Names MUST be full English words that state intent. Abbreviations other than widely known
ones (`id`, `sql`, `url`, `io`) MUST NOT be used.

- Kind: process
- Verify: review `naming`

### MG-REQ-0189 · Portable paths

Code MUST handle paths with the standard library's path types and compare them by
components, never as strings joined with `/` or `\`. Every path a tool prints (findings,
reports, errors) MUST be relative to the workspace root when it lies inside it and MUST use
`/` as the separator on every operating system. Tests that touch paths MUST pass on Linux,
macOS and Windows.

- Kind: process
- Verify: review `portable-paths`
- Decision: 0004

### MG-REQ-0174 · Invalid states unrepresentable

Domain values MUST use enums and newtypes rather than strings and boolean flags when the set
of valid values is known.

- Kind: process
- Verify: review `types`

### MG-REQ-0175 · Public items documented

Every public item MUST have documentation stating what it does and its errors, with an
example where useful.

- Kind: process
- Verify: check `missing-docs`

## Content checks

The checks `language`, `size`, `secrets` and `sql-concatenation` read files, not the build.
These rules define what each one scans and reports, so that their result is not left to the
implementer (decision 0002).

### MG-REQ-0176 · Scope of the content checks

The content checks MUST scan the files tracked by git (`git ls-files`) and skip every path
that has a directory named `fixtures` and the generated files `spec/RULES.md`
and `spec/crates.md`. Each finding MUST be reported as
`<path>:<line>: <check>: <message>`, sorted by path and line.

- Kind: process
- Verify: review `content-check-scope`
- Decision: 0002

### MG-REQ-0177 · Language check

The `language` check MUST report every line of a tracked text file that contains an alphabetic
character outside ASCII. It is a warning: it MUST always exit with success.

- Kind: process
- Verify: check `language`
- Depends: MG-REQ-0176, MG-REQ-0001
- Decision: 0002

### MG-REQ-0178 · Size check

The `size` check MUST measure Rust files (`*.rs`) only, tests included, and fail on:

1. MG-REQ-0178.1: a file of more than 400 lines;
2. MG-REQ-0178.2: a function of more than 50 lines, counted from the line of `fn` to its
   closing brace, both included, blank and comment lines included.

An item is exempt when it carries the written justification MG-REQ-0012 asks for, as a
waiver comment `// size: <reason>` with a non-empty reason: in the first five lines of the
file for a file, or on the line directly above the function's attributes and documentation
for a function. A waiver is not an allowlist: the review checks each reason, and the pull
request repeats it.

- Kind: process
- Verify: check `size`
- Depends: MG-REQ-0176, MG-REQ-0012
- Decision: 0002

### MG-REQ-0179 · Secrets and artifacts check

The `secrets` check MUST fail on:

1. MG-REQ-0179.1: a line that matches `-----BEGIN [A-Z ]*PRIVATE KEY-----`,
   `AKIA[0-9A-Z]{16}`, `gh[pousr]_[A-Za-z0-9]{36,}`, `github_pat_[A-Za-z0-9_]{22,}` or
   `xox[abprs]-[A-Za-z0-9-]{10,}`;
2. MG-REQ-0179.2: a file named `.env` or `.env.<anything>`, or with extension `.pem`,
   `.key`, `.p12` or `.pfx`;
3. MG-REQ-0179.3: a build artifact: a path under `target/`, or a file with extension
   `.rlib`, `.rmeta`, `.so`, `.dylib`, `.dll`, `.exe`, `.o`, `.a`, `.pyc` or `.whl`;
4. MG-REQ-0179.4: a data file outside a `tests/` directory: extension `.parquet`, `.csv`,
   `.tsv`, `.arrow`, `.feather`, `.avro`, `.duckdb`, `.db`, `.sqlite` or `.xlsx`;
5. MG-REQ-0179.5: commented-out code in a Rust file: a comment line that starts with `//`
   but not `///` or `//!`, and whose text, trimmed, ends with `;`, `{` or `}`.

Secrets that match no pattern are left to review (MG-REQ-0016).

- Kind: process
- Verify: check `secrets`
- Depends: MG-REQ-0176, MG-REQ-0016
- Decision: 0002

### MG-REQ-0184 · SQL concatenation check

The `sql-concatenation` check MUST fail on a Rust string literal passed to `format!`,
`write!`, `writeln!` or `concat!` whose text, trimmed and compared without case, starts with
`SELECT`, `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `CREATE`, `DROP`, `ALTER`, `WITH`, `COPY` or
`ATTACH` and contains a `{` placeholder. A literal is exempt when the line directly above it
is the waiver comment `// sql: identifiers quoted by <function>`, naming the dialect's
quoting function (MG-REQ-0007), until phase 0.9 (MG-REQ-0151.3); the review checks that
every placeholder is such an identifier. No other way around the check is allowed: building
the same text with `concat`, `push_str` or `+` breaks this rule. Text that must be composed
from data, such as a macro definition sent to the parser, is joined inside SQL with the data
bound as a parameter.

- Kind: process
- Verify: check `sql-concatenation`
- Depends: MG-REQ-0176, MG-REQ-0007
- Decision: 0002

### MG-REQ-0151 · SQL text is a type

Statement text MUST reach a database only as a value of one SQL text type, never as a
`String` or `&str`:

1. MG-REQ-0151.1: the type is built only from constant text written in the source code, from
   identifiers and literals quoted by the quoting module (MG-REQ-0152), and from other values
   of the type; values travel only as bound parameters (MG-REQ-0007);
2. MG-REQ-0151.2: every function of the Database port that runs or parses a statement takes
   this type (MG-REQ-0194);
3. MG-REQ-0151.3: text that Mergus does not write is wrapped by one named function of the
   port: what DuckDB itself returns, such as a parsed definition, the SQL of the project
   (models, macros and tests, already checked as MG-REQ-0374 says) and the queries of Menura.
   The check holds the closed list of the places that call it, each with the text it wraps;
   a call anywhere else fails. The waiver of MG-REQ-0184 is no longer accepted.

- Kind: process
- Phase: 0.9
- Verify: check `typed-sql`
- Decision: 0121, 0160

### MG-REQ-0152 · One quoting module

Identifiers and string literals MUST be quoted by one module of `mergus-ports`, one function
per dialect and kind. No other function in the workspace doubles a quote character or
wraps text in quotes to build a statement.

- Kind: process
- Phase: 0.9
- Verify: check `typed-sql`
- Decision: 0121

### MG-REQ-0153 · Port failures are typed

A port failure MUST carry its kind, never only a message. Each kind is a diagnostic code with
its exit code; the internal error `MG-1304` is left for defects of Mergus itself:

| Kind | Code | Exit code | Retryable |
|---|---|---|---|
| The source or storage cannot be reached | `MG-0104` | 3 | yes |
| An operation timed out | `MG-0105` | 3 | yes |
| The disk or the quota is full | `MG-0106` | 3 | yes |
| Access is denied | `MG-0107` | 6 | no |
| An expected file or object is missing | `MG-0108` | 1 | no |
| A file or object cannot be decoded | `MG-0109` | 1 | no |

1. MG-REQ-0153.1: the kind is set in the port, where the cause is known, and never guessed from
   the text of a message. An extension whose host cannot be reached is `MG-0104`; a Python
   interpreter that is not found is `MG-0108`.
2. MG-REQ-0153.2: a failure that another rule gives its own code (for example `MG-0506` or
   `MG-0902`) keeps that code, its exit code and its message, which includes the port's. The six
   codes are for the failures that had none.
3. MG-REQ-0153.3: a failure of none of the six kinds that no rule gives a code is `MG-1304`,
   because Mergus did not foresee it. A cancellation is not a failure (MG-REQ-0708.1).
4. MG-REQ-0153.4: the diagnostic of these seven codes, when it comes from a port, names the port,
   the operation and the path or host, never a secret (MG-REQ-1002).

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_0153_port_failures_are_typed`
- Decision: 0121, 0151

### MG-REQ-0154 · One module computes civil time

Civil dates, timestamps, intervals and partition grains MUST be computed by one module, in
the lowest crate that needs them (MG-REQ-0120); every other crate calls it.

- Kind: process
- Phase: 0.9
- Verify: review `one-time-module`
- Decision: 0121

### MG-REQ-0155 · One contract validator

Every document checked against a JSON Schema of the root `schemas/` MUST be checked by one
function of `mergus-contracts`. The schemas of the project files and those of Menura are not in
it: they use keywords that the contracts do not.

- Kind: process
- Phase: 0.9
- Verify: review `one-validator`
- Decision: 0121, 0151
