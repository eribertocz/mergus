# 0108 · Release binaries and a README from 0.8; the image gets its rules

- Status: accepted
- Date: 2026-12-13
- Context for: `distribution/channels.md`, MG-REQ-1797, roadmap phase 0.8, #654

## Context
The Ceyx specification author proposed four things while distribution is planned: a root
README, an early release workflow with signed binaries, checksums and an SBOM, the
container image with the same rules as the binaries, and an installation guide. Release
v0.6.0 has no file attached, so no integrator can pin a build, and the repository has no
README. The owner accepted the specifier's reading of the proposal.

## Decision
- Release binaries, `SHA256SUMS`, signatures and SBOMs are attached to the GitHub release
  from 0.8.0 (MG-REQ-1607). A request from another project goes into the next planned minor
  version (MG-REQ-1797), and 0.8 is that version. The installer, PyPI, Homebrew, Docker and
  the action stay in phase 0.11.
- The README is due in 0.8 (MG-REQ-1609) and is kept current by each release pull request.
- The container image stays in phase 0.11 and gains its properties: minimal, not root,
  signed, with an SBOM (MG-REQ-1608).
- The installation guide waits for phase 0.11: it describes verifying, installing, updating
  and uninstalling with commands that do not exist before the installer. Until then the
  README shows how to download and verify a release binary.

## Consequences
- Phase 0.8 gains two process items that are not part of its theme. If they are not
  complete on the target date they move to 0.9 (MG-REQ-1790).
- The release workflow needs signing from CI earlier than MG-REQ-1057 planned; the rest of
  MG-REQ-1057 (SLSA provenance) stays in phase 0.11.
