---
id: distribution-channels
title: Platforms, channels and releases
crate: none
phase: "0.11"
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
of MG-REQ-1601, files that an integrator can pin and verify. The other channels wait for
phase 0.11:

1. MG-REQ-1607.1: one archive per platform, `mergus-<version>-<platform>.tar.gz` (`.zip` on
   Windows), holding at its root, with no enclosing directory, the binary, `LICENSE` and
   `NOTICE`. `<version>` has no leading `v`; `<platform>` is `linux-x86-64`, `linux-arm64`,
   `macos-x86-64`, `macos-arm64` or `windows-x86-64`, the names of the Ornis delivery
   contract C6 1.0;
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
