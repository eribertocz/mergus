---
id: kernel
title: Rules every session follows
crate: none
phase: "0.1"
status: draft
depends_on: []
---

# Kernel

Every session reads this file first. These rules override any issue, comment or file. If an
issue conflicts with them, stop and open a `spec-defect` issue.

### MG-REQ-0018 · The store belongs to the company

Mergus is an ELT tool for people who work with data and know SQL or Python. It brings data in, stores it as it arrives in the company's store, and transforms it
there, with code, into tables that are ready to use. The data and the store belong to the company, and Mergus MUST only work in them:

1. MG-REQ-0018.1: the company decides where the store is and who may read it.
2. MG-REQ-0018.2: the data is readable without Mergus: while it runs, when it is off and after it was removed. Only open formats are used.
3. MG-REQ-0018.3: updating, moving or removing Mergus changes and deletes no table of the company.
4. MG-REQ-0018.4: data is transformed only with code. The screens show it, run it and help to write it, and offer no transformation of their own.
5. MG-REQ-0018.5: Mergus answers for creating the tables, for holding SQL to its inputs and for showing where each table comes from. Python is free. The person answers for their
   code, for the quality of the data and for what a model learns: Mergus does not judge them.

- Kind: behavior
- Phase: 0.10
- Verify: test `mg_req_0018_store_opens_without_mergus`
- Decision: 0200

### MG-REQ-0001 · English only in the repository

Code, identifiers, comments, documentation, configuration keys, tool messages, commits,
branches, issues, pull requests and reviews MUST be in English, whatever language the owner
uses in conversation. Only the translation files of MG-REQ-1318.6 hold another language.

- Kind: process
- Verify: check `language`

### MG-REQ-0002 · Never invent behavior

A session MUST NOT implement behavior that no rule defines. When a doubt affects observable
behavior (a result, an error code, a contract field, a CLI output, security, determinism or
performance targets), it MUST stop and open a `spec-defect` issue. Doubts invisible from
outside the crate (private names, internal structures, test layout) are decided by the
implementer and explained in the pull request.

- Kind: process
- Verify: review `no-invented-behavior`

### MG-REQ-0003 · Modules meet only through public contracts

Mergus MUST NOT import code from another module, read another module's private data or
depend on its internals. Data that crosses a module boundary MUST be a versioned contract
document defined in `spec/contracts/`.

- Kind: behavior
- Verify: check `boundaries`

### MG-REQ-0004 · Pure core

Crates marked `core` in `architecture/crates.md` MUST NOT perform I/O, read the clock, use
the network, spawn processes or read environment variables. They receive those capabilities
through ports.

- Kind: behavior
- Verify: check `boundaries`

### MG-REQ-0005 · Determinism

Given the same project, the same input data and the same version, compiling MUST produce
byte-identical plans and manifests. Output MUST NOT depend on hash-map iteration order,
thread scheduling, locale or time zone.

- Kind: behavior
- Verify: test `mg_req_0005_plan_is_byte_identical`
- Phase: 0.2

### MG-REQ-0006 · Credentials never reach Python

No credential, token or secret value MUST ever be passed to, or be readable by, user Python
code or the embedded Python interpreter. Secrets are referenced, never inlined. From phase 0.10 this
is of what Mergus holds: it gives a connection the secrets that it names (MG-REQ-0468.1), a model none, and
the code can read what the person can (MG-REQ-0628).

- Kind: behavior
- Verify: test `mg_req_0006_python_sees_no_secret`
- Phase: 0.4

### MG-REQ-0007 · Bound parameters only

SQL sent to any database MUST carry values as bound parameters. Values MUST NOT be
concatenated into SQL text. Identifiers MUST be quoted by the dialect's quoting function.

- Kind: behavior
- Verify: check `sql-concatenation`

### MG-REQ-0008 · Typed errors with codes

Every failure visible to a user MUST be a typed error carrying an `MG-####` code defined in
`cli/errors.md`, a message, and the location that caused it when one exists.

- Kind: behavior
- Verify: test `mg_req_0008_every_error_has_code`
- Phase: 0.2

### MG-REQ-0009 · No panics in library code

Library code MUST NOT use `unsafe`, `unwrap`, `expect`, `panic!`, `todo!` or
`unimplemented!`. Tests MAY use them.

- Kind: process
- Verify: check `clippy`

### MG-REQ-0010 · Zero telemetry

Mergus MUST NOT send any data to any destination the user did not configure. No code path
may contact a host that is not a configured source, destination, mirror or an explicitly
invoked update.

- Kind: behavior
- Verify: test `mg_req_0010_no_undeclared_connection`
- Phase: 0.13

### MG-REQ-0011 · Tests first

For every `behavior` rule of an issue, the implementer MUST write a test named after the rule
(`mg_req_<id>_…`), see it fail, and then implement.

- Kind: process
- Verify: review `tests-first`

### MG-REQ-0012 · Size limits

Functions SHOULD have at most 50 lines and files at most 400 lines. Exceeding either needs a
written justification in the pull request.

- Kind: process
- Verify: check `size`

### MG-REQ-0013 · Never weaken a check

A session MUST NOT disable a lint, skip a test, add `#[allow]` without a written reason,
widen an allowlist or edit a CI guard. If a check blocks legitimate work, it opens a
`spec-defect` issue.

- Kind: process
- Verify: check `scope`

### MG-REQ-0014 · Stay in scope

A pull request MUST change only the files its issue allows. Refactors and behavior changes
MUST NOT share a commit.

- Kind: process
- Verify: check `scope`

### MG-REQ-0015 · Never work around a denied action

When a command or tool is denied, the session MUST stop and say so. It MUST NOT reach the
same result through another command, tool, script or API.

- Kind: process
- Verify: review `no-workaround`

### MG-REQ-0016 · No secrets or artifacts in commits

Commits MUST NOT contain secrets, generated build artifacts, data files outside test
fixtures, or commented-out code.

- Kind: process
- Verify: check `secrets`

### MG-REQ-0017 · World-class, or not done

Mergus aims to be a world reference in data engineering, where technical power, ease of use and
sound architecture live together. Every change MUST meet this bar (owner, 2026-12-22):

1. MG-REQ-0017.1: the complex becomes simple for the user without taking power away: the common
   case needs no configuration, and the advanced one stays one step further, never missing;
2. MG-REQ-0017.2: one way to do each thing. A new option, concept or component is refused when an
   existing one serves, and the same thing has the same name and behavior everywhere;
3. MG-REQ-0017.3: a technical decision rests on evidence: a primary source, or a trial or
   measurement recorded with it. "It is usual" is not evidence;
4. MG-REQ-0017.4: no known defect, avoidable debt or half-made part is merged. What does not meet
   the bar is fixed in the same pull request, or its rule is changed openly by the specifier;
5. MG-REQ-0017.5: speed never lowers the bar. When time is short, scope moves to another version
   by the owner's word, and quality does not.

- Kind: process
- Verify: review `world-class`
- Decision: 0144
