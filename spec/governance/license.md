---
id: governance-license
title: License, contributions and trademark
crate: none
phase: "0.1"
status: draft
depends_on: [governance-workflow]
---

# License

### MG-REQ-1741 · Apache-2.0

All code MUST be licensed Apache-2.0. Crates published for reuse MUST be dual
`MIT OR Apache-2.0`.

- Kind: process
- Verify: check `license-headers`

### MG-REQ-1742 · DCO, no CLA

Merged into MG-REQ-1748 (decision 0124).

- Kind: process
- Verify: test `mg_req_1748_dco_fork_commit_without_sign_off_fails`
- Status: retired
- Decision: 0124

### MG-REQ-1743 · No relicensing

`LICENSE-PLEDGE.md` MUST state that published code will never move to a source-available
license (BSL, SSPL, ELv2 or similar). Everything in this specification is open; there is no
open core.

- Kind: process
- Verify: review `license-pledge`

### MG-REQ-1744 · Governance files

The repository MUST contain `LICENSE`, `NOTICE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`
(Contributor Covenant), `SECURITY.md`, `GOVERNANCE.md` and `TRADEMARKS.md`.

- Kind: process
- Verify: check `governance-files`

### MG-REQ-1745 · Dependency licenses

`cargo-deny` MUST reject dependencies under licenses that are not OSI-approved.

- Kind: process
- Verify: check `cargo-deny`

### MG-REQ-1746 · Contents of `deny.toml`

`deny.toml` MUST configure `cargo deny check` so that it fails on:

1. MG-REQ-1746.1: a license outside this list: `Apache-2.0`,
   `Apache-2.0 WITH LLVM-exception`, `MIT`, `MIT-0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`,
   `Unicode-3.0`, `MPL-2.0`, `BSL-1.0`; and a crate whose license cannot be determined;
2. MG-REQ-1746.2: a security advisory, an unmaintained crate or a yanked version;
3. MG-REQ-1746.3: a source other than crates.io (no other registry, no git dependency);
4. MG-REQ-1746.4: a wildcard version requirement.

5. MG-REQ-1746.5: anything else, except the exceptions of the table below. Each exception is
   limited to one crate or one advisory and carries its reason in `deny.toml`.

| Exception | Scope | Reason | Remove when |
|---|---|---|---|
| License `CC0-1.0` | crate `tiny-keccak` only | Public domain; reached through `arrow` of `duckdb` | No dependency needs it |
| Advisory `RUSTSEC-2026-0543` | `chrono` | Unmaintained notice, no vulnerability; reached through `arrow` of `duckdb` | `duckdb` no longer pulls it |
| Advisory `RUSTSEC-2026-0542` | `humantime` | Unmaintained notice, no vulnerability; dev-dependency only, reached through `sqllogictest` | `sqllogictest` no longer pulls it |

6. MG-REQ-1746.6: the checks read the graph of the platforms of MG-REQ-1601 and of
   `x86_64-unknown-linux-gnu`, where CI runs: a crate that only another platform would use is
   in nothing Mergus ships.

Two versions of one crate are refused (MG-REQ-0156), except these. Each is the older line that
one dependency still pulls, and goes when that dependency no longer does. The `skip` entry
names the line, not the exact version, so that a patch update needs no change here:

| Crate and line | Pulled by |
|---|---|
| `base64` 0.22 | `reqwest` 0.12 |
| `sha2` 0.10, `digest` 0.10, `block-buffer` 0.10, `crypto-common` 0.1, `cpufeatures` 0.2 | `dbus-secret-service` of `keyring` |
| `foldhash` 0.1, `hashbrown` 0.15 | `hashlink` of `duckdb` |
| `getrandom` 0.2 | `ring` of `rustls` |
| `getrandom` 0.3 | `ahash` of `arrow` |
| `num-bigint` 0.4 | `num` of `dbus-secret-service`, `fraction` of `jsonschema` |
| `strum` 0.27, `strum_macros` 0.27 | `duckdb` |
| `syn` 2 | `strum_macros`, `tracing-attributes` and other macros |
| `windows-sys` 0.60 | `keyring` |

Adding a license, an exception or a second version needs a specification change and the owner's approval of `deny.toml` (MG-REQ-1723).

- Kind: process
- Verify: check `cargo-deny`
- Depends: MG-REQ-0125, MG-REQ-1745
- Decision: 0003, 0021, 0028, 0145, 0154

### MG-REQ-1747 · License check

The `license-headers` check of `cargo xtask ci` MUST fail when a workspace member's
`Cargo.toml` does not declare `license = "Apache-2.0"`, directly or through
`license.workspace = true` with that value in the root `Cargo.toml`, or when a member that may
be published (`publish` not `false`) does not declare `MIT OR Apache-2.0`. Source files carry
no license header.

- Kind: process
- Verify: check `license-headers`
- Depends: MG-REQ-1741
- Decision: 0009

### MG-REQ-1748 · DCO check

Every external contribution carries `Signed-off-by` (Developer Certificate of Origin); no
contributor license agreement is used. The `commit-format` guard MUST also fail when the pull
request comes from a fork (its head repository differs from its base repository) and a
single-parent commit lacks a `Signed-off-by: <name> <email>` line whose email equals the commit
author's email.

- Kind: process
- Verify: test `mg_req_1748_dco_fork_commit_without_sign_off_fails`
- Depends: MG-REQ-1732
- Decision: 0009, 0124

### MG-REQ-1749 · Governance files check

The `governance-files` check of `cargo xtask ci` MUST fail when a file listed in MG-REQ-1744 or
`LICENSE-PLEDGE.md` is missing or empty, or when `CODE_OF_CONDUCT.md` does not contain
`Contributor Covenant`.

- Kind: process
- Verify: check `governance-files`
- Depends: MG-REQ-1744, MG-REQ-1743
- Decision: 0009
