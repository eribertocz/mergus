---
id: distribution-channels
title: Platforms, channels and releases
crate: none
phase: "0.13"
status: draft
depends_on: [security-protection]
---

# Channels

| Channel | MVP |
|---|---|
| Installer `install.sh` / `install.ps1` (version pinnable in the URL) | yes |
| GitHub Releases | yes |
| PyPI (`pip install mergus`, `uvx mergus`): maturin wheel with the binary and `mergus.testing` | yes |
| Homebrew (tap, then core) | yes |
| Docker: multi-arch distroless non-root image, plus a `-python` variant | yes |
| GitHub Action `setup-mergus` with cache | yes |
| WinGet, Scoop, apt/rpm, conda-forge, Nix flake, mise/aqua, devcontainer feature, Helm | after MVP |

### MG-REQ-1601 · Platforms

Every release MUST ship static binaries for Linux x86_64 and arm64 (musl), macOS arm64 and
x86_64, and Windows x64.

- Kind: process
- Verify: check `release-artifacts`

### MG-REQ-1606 · Every shipped platform is tested

Every platform of MG-REQ-1601 MUST be tested, not only built:

1. MG-REQ-1606.1: every pull request runs the test suite on Linux x86_64, macOS arm64 and
   Windows x64;
2. MG-REQ-1606.2: every nightly and every release also runs it on Linux arm64 and macOS
   x86_64, and runs the smoke test (`mergus schema --all`, whose `mergus_version` MUST equal the
   release version, then `mergus init --demo`, `mergus validate`, `mergus plan`) on each
   release binary itself, the static musl build included, before any channel publishes it;
3. MG-REQ-1606.3: a release with a platform that fails is not published on any channel.

- Kind: process
- Verify: check `platform-matrix`
- Decision: 0048

### MG-REQ-1602 · One artifact, many doors

Every channel MUST distribute the same signed binaries of the GitHub release, never a
separately built one.

- Kind: process
- Verify: check `release-artifacts`

### MG-REQ-1603 · Release in one gesture

A tag `v<semver>` MUST make `dist` publish every MVP channel, signed, with the generated
changelog.

- Kind: process
- Verify: check `release-trigger`

### MG-REQ-1604 · Release channels

Mergus MUST offer `stable`, `beta` and `nightly` channels.

- Kind: process
- Verify: check `release-channels`

### MG-REQ-1605 · Try without installing

`uvx mergus init --demo` and `docker run <image> init --demo` MUST work on a clean machine.

- Kind: behavior
- Verify: test `mg_req_1605_try_without_installing`

### MG-REQ-1607 · Release binaries before the channels

From version 0.8.0, a tag `v<semver>` MUST attach to its GitHub release, for every platform
of MG-REQ-1601, files that an integrator can pin and verify. PyPI follows in 0.10
(MG-REQ-1632); the other channels wait for phase 0.13:

1. MG-REQ-1607.1: one archive per platform, `mergus-<version>-<platform>.tar.gz` (`.zip` on
   Windows), holding at its root, with no enclosing directory, the binary, `LICENSE` and
   `NOTICE` (`NOTICES` from 0.9.0, MG-REQ-1631). `<version>` has no leading `v`; `<platform>` is
   `linux-x86-64`, `linux-arm64`, `macos-x86-64`, `macos-arm64` or `windows-x86-64`, the names
   of the Ornis delivery contract C6 1.0;
2. MG-REQ-1607.2: `mergus-<version>-<platform>.cdx.json`, the CycloneDX SBOM (1.5 or later) of
   each archive; `mergus-<version>-sha256sums.txt`, the output of `sha256sum` over every other
   file of .1 and .2 except the signatures, sorted by name; and for each of these files
   `<file>.sigstore.json`, a Sigstore bundle holding an in-toto statement whose predicate is
   SLSA Provenance version 1 and whose only subject is that file, signed keyless in CI by the
   release workflow for the tag and recorded in the public transparency log;
3. MG-REQ-1607.3: each binary passes the smoke test of MG-REQ-1606.2 before anything is
   attached, and when one platform fails nothing is attached;
4. MG-REQ-1607.4: the workflow builds from the tagged commit with `--locked` and attaches
   files only; it never creates the tag or the release (MG-REQ-1701).

- Kind: process
- Verify: check `release-artifacts`
- Depends: MG-REQ-1601, MG-REQ-1606
- Phase: 0.8
- Decision: 0108

### MG-REQ-1608 · The container image

The image of MG-REQ-1605 MUST hold the release's own Linux binaries (MG-REQ-1602) and
nothing a run does not need:

1. MG-REQ-1608.1: it is multi-arch (x86_64 and arm64), has no shell and no package manager,
   runs as a user other than root, works with a read-only root file system and a writable
   project volume, and its entry point is `mergus`;
2. MG-REQ-1608.2: it is signed with Sigstore from CI and has a CycloneDX SBOM attached, as
   the binaries are (MG-REQ-1057), and is published by version tag, so a digest can be
   pinned;
3. MG-REQ-1608.3: the `-python` variant follows the same items and adds only the Python
   environment of a Polars step.

- Kind: process
- Verify: check `release-artifacts`
- Decision: 0108

### MG-REQ-1609 · README

The repository MUST have a root `README.md` that says, in this order: what Mergus is, in
one paragraph; its status, the released version and what a user can do with it today; how
to try it from a release, with the verification of the download; and where the license, the
security policy and the contribution guide are. The release pull request MUST update the
status and the version.

- Kind: process
- Verify: review `readme-current`
- Phase: 0.8
- Decision: 0108

### MG-REQ-1629 · The release sheet

From version 0.9.0, the release workflow MUST attach the release sheet of the Ornis delivery
contract C6 1.0, `mergus-<version>-release.json`, written by the workflow from the release
files and from data in the repository, never by hand:

1. MG-REQ-1629.1: it is valid against `release-sheet-1.schema.json` of the pinned Ornis release
   (MG-REQ-1630.1) and has no member the schema does not define. `delivery_contract` is
   `"1.0"`, from phase 0.10 `"1.1"` (#783), `module` `"mergus"`, `version` the release version, `kind` `"tool"`, and `source`
   the repository `https://github.com/eribertocz/mergus`, the tag `v<version>`, its commit
   and `.github/workflows/release.yml`;
2. MG-REQ-1629.2: `platforms` are the five of MG-REQ-1601. `files` lists each archive (role
   `archive`) and each SBOM (role `bill_of_materials`) of MG-REQ-1607, sorted by name, with its
   platform, SHA-256 and size in bytes; nothing else. `programs` is `mergus`, role `main`;
3. MG-REQ-1629.3: `commands` holds exactly `version` `["--version"]`, `check_configuration`
   `["validate", "--project-file", "{configuration}", "--json"]`, `verify_backup`
   `["backup", "verify", "{source}", "--json"]` and `migrate`
   `["migrate", "--project-file", "{configuration}", "--json"]` (MG-REQ-1354, MG-REQ-1551,
   MG-REQ-1552). From phase 0.10 there is no `migrate` command, and `upgrade.migration` is `"none"` (MG-REQ-1546). It declares no `serve`, so C6 asks for no image file (its DLV-2.5): the image
   of MG-REQ-1608 is not a release file and is not listed. The version that declares `serve`
   adds the image file by a rule of its own;
4. MG-REQ-1629.4: `configuration` has `format` `"toml"`, `reference` the URL of
   `crates/mergus-project/schemas/project.schema.json` at the tag on GitHub, `schema` null, and
   `bindings` with `tls_reload` `"none"`, `secret_reference` `"file_table"`,
   `generated_secrets` `[]`, `peers` `{}` and every other binding null: Mergus has no listener,
   no identity and, in 0.9, no language key;
5. MG-REQ-1629.5: `exit_codes` lists every code of the table of `contracts/events.md` section
   2, each code of 10–19 on its own, with the table's meaning; `state` lists the places of
   MG-REQ-1550 and `backup` is `{"method": "stopped_copy"}`;
6. MG-REQ-1629.6: `upgrade` has `reads_state_from` `">=<previous minor>.0, <<next minor>.0"`
   (for 0.9.0, `">=0.8.0, <0.10.0"`), from phase 0.10 and until 1.0 `">=<this minor>.0, <<next minor>.0"`
   (for 0.10.0, `">=0.10.0, <0.11.0"`), because no state of a former minor version is read (MG-REQ-1546.2), `migration` `"command"`, from phase 0.10 `"none"`, `downgrade` `"restore_only"`
   (MG-REQ-1541.3) and `configuration_changes` with each key of the `project.toml` schema that this
   minor version renames or removes (MG-REQ-1546), in the form of Ornis's schema, `[]` when none;
   the workflow fails when a key of the previous minor version is missing from the current one and is not in that list;
7. MG-REQ-1629.7: `accepts` has one entry, `menura`, with the range `=<pin>` of MG-REQ-0299, or
   `>=<pin>, <=<next>` when `MENURA_NEXT_VERSION` is set (MG-REQ-0217.3); from phase 0.10 the
   range is the one the program accepts (MG-REQ-0221.4), `>=<pin>, <<next major>.0.0`. Its
   `contracts` are the
   documents Mergus reads (MG-REQ-0217.1), each with the range of the major version of its
   vendored schema. `provides` lists each contract under `schemas/` and the two documents Mergus
   emits for Menura, each with the version this release writes;
8. MG-REQ-1629.8: `resources` and `fixes_advisories` (the advisory identifiers the release
   fixes) are read from `release/sheet.toml`, which the release pull request updates;
   `resources` starts at `memory_mib` 512 and `disk_mib` 2048. `identity` is null and
   `advisories` is `https://github.com/eribertocz/mergus/security/advisories`;
9. MG-REQ-1629.9: the sheet is canonical JSON (MG-REQ-0208), is listed in the checksums file
   of MG-REQ-1607.2 and has its own `.sigstore.json`, made as for the other files.

- Kind: process
- Verify: check `release-artifacts`
- Phase: 0.9
- Depends: MG-REQ-1607, MG-REQ-1630, MG-REQ-1550
- Decision: 0138

### MG-REQ-1630 · The delivery check before publication

The release workflow MUST run the delivery check of the Ornis delivery contract,
`ornis-delivery check`, on every release file before it attaches any (C6 DLV-14.8):

1. MG-REQ-1630.1: one Ornis release is pinned in the repository under `vendor/ornis/<version>/`:
   a byte-for-byte copy of its `release-sheet-1.schema.json`, its `LICENSE`, and a file
   `SOURCE` with the repository URL, the tag, its commit, the SHA-256 of each copied file, and
   the name and SHA-256 of the `ornis-delivery` archive for `linux-x86-64`. Exactly one
   `<version>` directory exists. It is the latest Ornis release that knows the C6 version the
   sheet declares, and it changes only by a specification change that names it. The pinned
   version is `0.2.2`, tag `v0.2.2`, commit `a5c73f3e670c38a64d998d97e56a09874b61be44`;
2. MG-REQ-1630.2: the workflow downloads `ornis-<version>-linux-x86-64.tar.gz`, its
   `.sigstore.json` bundle and `ornis-<version>-sha256sums.txt` from the Ornis release. It runs
   the program only when the archive's SHA-256 equals the pinned one and the one in the sums
   file, and the bundle verifies with issuer `https://token.actions.githubusercontent.com`,
   subject `https://github.com/eribertocz/ornis/.github/workflows/release.yml@refs/tags/v<version>`,
   trigger `push`, a GitHub-hosted runner and repository identifier `1472578545` (Ornis C6
   DLV-14.12 and its CMP-6); otherwise the workflow fails;
3. MG-REQ-1630.3: it runs `ornis-delivery check <directory> --report <file>` on the directory
   that holds every release file, signatures included, after signing and before attaching;
4. MG-REQ-1630.4: an exit code other than 0, that is a finding (1) or a check that could not
   be completed (2), fails the workflow and nothing is attached (MG-REQ-1607.3). The report is
   kept as an artifact of the workflow run, never as a release file;
5. MG-REQ-1630.5: with no pinned Ornis release the workflow fails, so no release declares C6
   without being checked.

- Kind: process
- Verify: check `release-artifacts`
- Phase: 0.9
- Depends: MG-REQ-1607
- Decision: 0138

### MG-REQ-1631 · Notices and licenses in release files

From 0.9.0, every release file MUST name its licenses as C6 1.0 requires (Ornis C6 DLV-3.5 and
DLV-4.5), or `ornis-delivery check` reports `ORN_DLV_ARCHIVE_LAYOUT` (MG-REQ-1630):

1. MG-REQ-1631.1: every archive of MG-REQ-1607.1 holds at its root the regular files `LICENSE`
   and `NOTICES`, with exactly these names, and no `NOTICE`. `NOTICES` is the repository's
   `NOTICE`, then, for each third-party crate linked into that platform's binary, sorted by
   name and version, its name, version, SPDX license expression, copyright lines and the full
   text of each license it names. The release workflow writes it from the locked dependency
   graph of that target, never by hand;
2. MG-REQ-1631.2: every component of every SBOM of MG-REQ-1607.2 carries its license as an SPDX
   `expression` or a `license.id`; a component with only `license.name`, or with no license,
   fails the workflow before anything is signed or attached.

- Kind: process
- Verify: check `release-artifacts`
- Phase: 0.9
- Depends: MG-REQ-1607, MG-REQ-1630
- Decision: 0138

### MG-REQ-1634 · The archive holds the extensions it needs

From phase 0.13 each archive and image MUST hold the DuckDB extensions of MG-REQ-0194 that a
DuckLake store
needs (`ducklake`, `httpfs` and `parquet` when they are not built in), at the build of its DuckDB and with
the signature of DuckDB, which is still checked when they load. So a machine with no network creates a
project, runs and publishes. `sqlite`, `postgres`, the scanners and Python stay optional parts, downloaded
the first time, and the release sheet and the guide say so.

- Kind: behavior
- Phase: 0.13
- Verify: check `release-artifacts`
- Depends: MG-REQ-0194, MG-REQ-1607
- Decision: 0173
