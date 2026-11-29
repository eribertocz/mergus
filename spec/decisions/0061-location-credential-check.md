# 0061 · A deterministic check for credentials in a location

- Status: accepted
- Date: 2026-11-29
- Amends: 0054 (manifest, logical location)
- Context for: phase 0.5 (`contracts/manifest.md`, MG-REQ-0254)

## Context
MG-REQ-0254 said a location "MUST NOT contain a credential" without saying what counts as one.
The first implementation refused a query parameter whose name contained a word such as `key`
or `auth`. It missed libpq keyword strings (`host=db password=x`), which have no query, and
refused harmless names such as `author` or `keyspace`. Two implementations could disagree on
the same location, and a consumer could not predict which locations a manifest may hold.

## Decision
1. **Closed checks (MG-REQ-0254.1 to .5).** A location is refused only for a secret reference,
   user information before a host, or a parameter whose whole key is in a closed list. Query
   and fragment items and libpq-style keyword pairs are parameters; path segments are not, so
   Hive partitions such as `/key=1/` pass.
2. **Whole keys, normalized.** Keys are percent-decoded, lower-cased and have `-` read as `_`,
   so `X-Amz-Signature` and `x_amz_signature` are one key. Substrings never match.
3. **Azure containers.** `abfss://<container>@<account>` names a container, not a user, so the
   Azure schemes allow a part before `@` without `:`.
4. **Errors (MG-REQ-0254.6).** The error names the JSON pointer of the member, the check and
   the key, never the value. It gets a contracts code of its own.
5. **Credentials stay outside (MG-REQ-0254.7).** Mergus reads through secret references; a
   consumer through its own configuration.

## Consequences
- `mergus-catalog::check_location` replaces its word list with the closed key list and adds
  keyword pairs and the Azure exception; its tests cover `author`, `keyspace`, `/key=1/`, a
  libpq string and an `abfss://` container.
- A credential the list does not name is not detected; the list grows only by a decision.
