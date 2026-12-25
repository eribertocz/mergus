---
id: distribution-pypi
title: Mergus on PyPI, run with uvx
crate: none
phase: "0.10"
status: draft
depends_on: [distribution-channels]
---

# Mergus on PyPI

One command starts Mergus on a computer that has only [uv](https://docs.astral.sh/uv/):
`uvx mergus ui`. It is the first channel after the files of the release, because it is the
shortest way to try the UI (decision 0172). The other channels stay in 0.12.

### MG-REQ-1632 · The package of PyPI

From version 0.10.0, the release workflow MUST publish the package `mergus` on PyPI:

1. MG-REQ-1632.1: it has one wheel for each platform of MG-REQ-1601, whose only program is the
   binary of the archive of MG-REQ-1607 for that platform, byte for byte (MG-REQ-1602): nothing
   is compiled for the wheel. It holds `LICENSE` and `NOTICES`, has no dependency and no Python
   code, and there is no source distribution;
2. MG-REQ-1632.2: its version is the version of the release, its tags name the oldest system
   the binary runs on, and its metadata names the license, the repository and the changelog;
3. MG-REQ-1632.3: each wheel is installed on its platform from the file, before the tag exists
   and again in the release run, and `mergus --version`, `init --demo`, `validate` and `plan` pass from it;
4. MG-REQ-1632.4: it is published by the release workflow with the trusted publishing of PyPI,
   which needs no stored token, and with its attestations, in a job that has no other
   permission and runs only after every file of the release is attached (MG-REQ-1607.3);
5. MG-REQ-1632.5: when publishing fails, the files of the release stay, the run fails and says
   that running that job again publishes what is missing. A version on PyPI is never
   replaced.

- Kind: process
- Verify: check `release-artifacts`
- Depends: MG-REQ-1601, MG-REQ-1602, MG-REQ-1607
- Decision: 0172

### MG-REQ-1633 · One command from nothing to the UI

On a clean Linux, macOS or Windows computer with uv, `uvx mergus init --demo` followed by
`uvx mergus ui` in the project it made MUST open the UI, with nothing else to install. The README gives these
commands before the archives, and says how to update (`uvx mergus@latest`).

- Kind: process
- Verify: check `release-artifacts`
- Depends: MG-REQ-1430, MG-REQ-1632
- Decision: 0172
