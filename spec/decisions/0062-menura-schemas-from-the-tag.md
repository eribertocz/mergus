# 0062 · Vendored Menura schemas come from the Git tag

- Status: accepted
- Date: 2026-11-30
- Amends: 0058 (pinned Menura release)
- Context for: phase 0.5 (`contracts/menura-inputs.md`, MG-REQ-0299.2)

## Context
MG-REQ-0299.2 required copying the five schemas from the release download URLs, with the SHA-256
taken from the `digest` that GitHub reports for each release asset. The repository's deny rules
(MG-REQ-1721) block every command that reads releases (`gh api *releases*`, `curl`, `wget`).
They exist to protect owner-only release actions. As a result, an implementer session could not
read the assets or their digests, and #373 stopped.

## Decision
1. **Source.** The schemas are copied from `spec/contracts/schemas/<name>` of the tag
   `v<version>` of Menura's Git repository. Menura's `release-assets` workflow attaches exactly
   those files of the tag as release assets, so the bytes are the same.
2. **SOURCE file.** It records the repository URL, the tag, the commit the tag points to, and for
   each file its path and the SHA-256 of the copied bytes.
3. **Deny rules unchanged.** No check is weakened. Reading a public Git tag is ordinary source
   access.

## Consequences
- #373 copies the files from a checkout of the tag instead of the release downloads.
- A later pin bump repeats the same steps with the new tag.
