---
id: security-protection
title: Isolation, encryption, audit trail and supply chain
crate: mergus-security
phase: "0.6"
status: draft
depends_on: [security-secrets]
---

# Protection

### MG-REQ-1051 · Server-mode sandbox

In server mode, each Polars process with user code MUST run confined with Landlock (no files
outside its temporary directory and Python libraries, no network) and seccomp-bpf (only
needed system calls), with memory, CPU and time limits. Where Landlock is unavailable,
server mode MUST refuse third-party Python unless an equivalent external isolation is
configured. (After the MVP.)

- Kind: behavior
- Verify: test `mg_req_1051_server_sandbox_or_refuse`
- Phase: 1.1

### MG-REQ-1052 · TLS everywhere

Connections to sources, storage and remote catalogs MUST use TLS. A connection without
verified TLS MUST be accepted only when it is local:

1. MG-REQ-1052.1: a PostgreSQL connection, of a source or of a catalog, MUST verify the server's
   certificate and host name (`sslmode=verify-full`). The trusted roots are the driver's: the
   file the connection names in `sslrootcert`, kept as given, or else the driver's default root
   file (`~/.postgresql/root.crt` for libpq); Mergus adds no `sslrootcert`, and a connection
   whose roots are missing fails when it connects, with the driver's own error. A resolved
   connection whose `sslmode` is weaker is refused before connecting, with error `MG-1013` and
   exit code 1, whose message shows the connection without password (MG-REQ-1002);
2. MG-REQ-1052.2: a connection without `sslmode` gets `verify-full`; there is no `tls` key, and
   only a connection to a loopback address (`localhost`, `127.0.0.0/8`, `::1`) or a Unix socket
   MAY use a weaker `sslmode`, which is what local means here;
3. MG-REQ-1052.3: TLS is the one of the driver that opens the connection (the DuckDB
   `postgres` extension for PostgreSQL); rustls applies to the connections Mergus opens itself.

- Kind: behavior
- Verify: test `mg_req_1052_tls_required_outside_local`
- Decision: 0089, 0135

### MG-REQ-1053 · Encryption at rest

Raw MUST be encrypted (MG-REQ-0515) and gold MAY be, with `encrypted = true`, until phase 0.10; from then on the company decides it once for the store (MG-REQ-0543). Spill
files MUST be readable only by the running user and deleted at the end of the run.

1. MG-REQ-1053.1: `encrypted` is a boolean of `[gold]` in `project.toml`, default false; when
   true, the catalog is attached encrypted, an existing unencrypted gold catalog is
   refused as MG-REQ-0515 refuses raw, and each manifest table entry says `encrypted: true`;
2. MG-REQ-1053.2: DuckDB's temporary directory and the Python child's `TMPDIR` are one
   directory per run, created readable and writable only by the running user (mode `0700`; on
   Windows, an access list with the user alone from phase 0.7, and until then the access list
   it inherits from its parent), and removed with its content when the run
   ends, whether it succeeded, failed or was cancelled; a directory left by a crashed run is
   removed by the next run. A locked DuckDB session spills into a directory of its own inside
   it (MG-REQ-0134.3).

- Kind: behavior
- Verify: test `mg_req_1053_spill_files_private_and_deleted`
- Decision: 0089

### MG-REQ-1054 · Hash-chained journal

Each journal entry MUST include the hash of the previous one. `mergus audit verify [--env]`
MUST walk the journal and manifest chains and report any deletion, edit or reordering:

1. MG-REQ-1054.1: the chained journal is the audit log, `audit.jsonl` in the ops directory
   (MG-REQ-0278.1), append-only, written only by `mergus-ops`, never loaded into the ops
   tables and never expired. From phase 0.10 it is a table of operations (MG-REQ-0536.2) that only gains rows, one for each line, with
   the same bytes, chain and terms. The run journals of MG-REQ-1102 are not chained;
2. MG-REQ-1054.2: each line is the canonical JSON (MG-REQ-0208) of one entry of
   MG-REQ-1055.1, whose `previous` is `sha256:` and the 64 lowercase hexadecimal digits of
   the SHA-256 of the previous line's bytes without its line feed, and
   `sha256:` and 64 zeros for the first line; `sequence` counts from 1;
3. MG-REQ-1054.3: `mergus audit verify [--env <name>]` (default `prod`) reads `audit.jsonl`
   and the manifests of the environment from its pointer back through
   `previous_manifest_id`, checking `hash` and `previous_hash` (MG-REQ-0250). It changes
   nothing and writes no journal;
4. MG-REQ-1054.4: each finding is a `diagnostic` error: `MG-1015` for an audit line that is
   not valid JSON or whose `sequence` or `previous` does not follow the line before (an edit,
   deletion or reordering of the line before it), naming the line number; `MG-1016` for a
   manifest whose `hash` or `previous_hash` does not verify or whose previous manifest is
   missing, naming the manifest. All findings are reported, then the command ends with exit
   code 6; with none it prints one line per chain with its length and ends with 0. A missing
   `audit.jsonl` is an empty chain;
5. MG-REQ-1054.5: the lines of MG-REQ-1054.4 go to standard output in human output, in this
   order: `audit: <n> entries`, then `manifests <environment>: <n> manifests`, with `<n>` in
   decimal and `entry`/`manifest` when `<n>` is 1. With `--json` they are not printed: the
   stream is `run_started`, the findings as `diagnostic` events, and `run_finished`; the
   `mergus_events` contract does not change. `audit verify` is not an audited action
   (MG-REQ-1055.2).

- Kind: behavior
- Verify: test `mg_req_1054_audit_verify_detects_tampering`
- Phase: 0.7
- Depends: MG-REQ-0148, MG-REQ-0250
- Decision: 0095, 0098

### MG-REQ-1055 · Audited actions

`run`, `promote`, `rollback`, `backfill`, `forget`, `secret rotate`, PII decision changes,
`allow` reasons and label removals MUST be journaled with who, when, from where and which
identity:

1. MG-REQ-1055.1: each action appends one entry to the audit log of MG-REQ-1054.1 when it
   ends, with `sequence`, `previous`, `time` (MG-REQ-0296.3), `action` (the command, such as
   `run`), `run_id`, `environment`, `actor` (who, MG-REQ-1108), `host` (from where: the host
   name the operating system reports, through the `Environment` port; absent when it reports
   none or an empty name), `exit_code`, and
   `identity` (which identity, MG-REQ-1011) from phase 0.13, absent before. It holds no secret
   and no row value;
2. MG-REQ-1055.2: in this phase the audited actions are `run` and `backfill`; each other
   action listed is audited by the issue that adds it, and changes of PII decisions and of labels from
   phase 0.13: the first command that reads a changed decision writes the entry. A command whose ops directory cannot be
   written warns as MG-REQ-1102.5 and appends nothing;
3. MG-REQ-1055.3: later versions add `model_change` (phase 0.12, MG-REQ-1475), and `import` with its
   activation (phase 0.13, MG-REQ-1558, MG-REQ-1559), whose entries carry members of their own.

- Kind: behavior
- Verify: test `mg_req_1055_sensitive_actions_journaled`
- Phase: 0.7
- Decision: 0095, 0098

### MG-REQ-1056 · Right to be forgotten

`mergus forget --subject <column>=<value>` MUST pseudonymize the value, find affected tables
by lineage, delete the rows in the store (MG-REQ-0548) and the work folder, publish normally, expire older versions
holding the data, and record an erasure certificate that holds the pseudonym, never the
value. (After the MVP.)

- Kind: behavior
- Verify: test `mg_req_1056_forget_erases_and_certifies`
- Phase: 1.1

### MG-REQ-1057 · Signed releases

Releases MUST be signed keylessly with Sigstore from CI, with SLSA provenance and a CycloneDX
SBOM attached. `cargo-deny` and `cargo-audit` MUST pass on every pull request.

- Kind: process
- Verify: check `release-signing`
- Phase: 0.13

### MG-REQ-1058 · Verified extensions

DuckDB extensions and ADBC drivers MUST be loaded only from signed sources or pinned by hash,
never downloaded unverified at run time.

1. MG-REQ-1058.1: DuckDB runs with `allow_unsigned_extensions` false and autoinstall and
   autoload off; an extension whose signature DuckDB rejects fails with error `MG-1014`, exit
   code 6, not retryable, whose message names the extension and the cache directory
   (MG-REQ-0194.2), carries DuckDB's own text, and says to delete the cached file so that it is
   downloaded again. This is a typed error of its own in the `Database` port, distinct from the
   missing extension of MG-REQ-0194.3. Mergus never retries it unsigned.

- Kind: behavior
- Verify: test `mg_req_1058_unverified_extension_refused`
- Decision: 0089

### MG-REQ-1074 · Only the secrets that Mergus gives

DuckDB MUST use no credential but those that Mergus gave it for this session. By itself it also takes the persistent secrets of the user's home and, from any
PostgreSQL that it attaches, those of a table `duckdb_secrets`; one with a longer prefix wins over the one of Mergus, so that whoever writes there chooses the account that receives the data:

1. MG-REQ-1074.1: `secret_directory` is an empty folder of the session in the work folder, set before the first secret. `allow_persistent_secrets = false` is not used: with it, DuckDB 2.0.1 attaches no PostgreSQL.
2. MG-REQ-1074.2: every PostgreSQL is attached with its table of secrets turned off: `SECRET_STORAGE_TABLE ''` in a source (MG-REQ-0196.2) and `META_SECRET_STORAGE_TABLE ''` in the catalog of the store (MG-REQ-0544.4).
3. MG-REQ-1074.3: `allow_community_extensions` is `false` and `allow_extension_repositories` is `'forbidden'`, so only what the DuckDB team signs is loaded (MG-REQ-1058).
4. MG-REQ-1074.4: with the data in an object store, a session that is closed to the outside (MG-REQ-0606.4) loads `httpfs`, makes its secret and names the prefix in `allowed_directories` and the certificates in `allowed_paths`
   before `enable_external_access = false`: afterwards DuckDB refuses each of these.
5. MG-REQ-1074.5: it is tried with a persistent secret in the home and another in the table, both for the prefix of the data: neither is listed nor used.

- Kind: behavior
- Verify: test `mg_req_1074_only_the_secrets_mergus_gives`
- Phase: 0.10
- Depends: MG-REQ-0194, MG-REQ-0551, MG-REQ-1001, MG-REQ-1058
- Decision: 0201
