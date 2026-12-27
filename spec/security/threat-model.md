---
id: security-threat-model
title: Threat model, local data at rest and child processes
crate: mergus-security
phase: "0.9"
status: draft
depends_on: [security-protection, security-secrets]
---

# Threat model

This section is the threat model of Mergus. Every rule under `security/` answers one of its
threats; a change that adds an asset, a trust boundary or an attacker updates it first.

## 1. Assets

| Asset | Where it lives |
|---|---|
| Source credentials and secrets | The secret chain (MG-REQ-1001); never in a project file |
| Raw rows, PII included | Raw storage, encrypted (MG-REQ-0515) |
| Stored intermediates | The raw store, schema `intermediate`, encrypted as raw (MG-REQ-0526) |
| Dev raw and its ops | `mergus/dev/<h>/<environment>/` under the user cache directory; every personal value masked (MG-REQ-1205) |
| Raw encryption keys | The raw catalog (MG-REQ-0515.1) |
| Pseudonym keys | The secret chain (MG-REQ-1033) |
| Copies of the sources for a draft | A store of the draft, encrypted as raw, under the user cache directory (MG-REQ-1483) |
| Trained models and reports that models write | `files/` of the project, not encrypted, out of Git (MG-REQ-0628) |
| Candidates | `.mergus/work/` until published (MG-REQ-0705) |
| The first address of `mergus ui`, with its token | A file under `.mergus/work/` for 60 seconds at most, usable once (MG-REQ-1431.7) |
| Failing-row samples, journals | The ops database and the ops directory (MG-REQ-0278) |
| The audit log | `audit.jsonl` in the ops directory (MG-REQ-1054) |
| Gold and its manifests | Gold storage (MG-REQ-0250) |

## 2. Trust boundaries

1. The project files: written by the user or by a stranger, trusted as configuration, never as code
   that may read the host (MG-REQ-0807, MG-REQ-0134) and never to name a program to run
   (MG-REQ-1068).
2. The Python child: runs user code with a clean environment (MG-REQ-1003) and, from phase
   0.9, confined by the operating system, with no network and no file outside its own
   directory (MG-REQ-0688); its output is data, never commands.
3. Sources and storage: reached over verified TLS (MG-REQ-1052) with the least identity
   (MG-REQ-1011); what they return is data.
4. The local disk: shared with every process of the same user, and readable by anyone who
   holds the disk or a backup of it.
5. The edges (CLI, Python, MCP, HTTP): each request passes the same checks as the command it
   names (MG-REQ-0116).
6. The local server of `mergus ui` (phase 0.10): any page of the user's browser and any process
   of the machine can reach its port; only the session of the person who started it is served
   (MG-REQ-1431). A dropped file is data, never code (MG-REQ-1451), and cannot exhaust the machine (MG-REQ-0461.10).
7. Programs Mergus fetches or finds (Menura, `uv`, extensions): fetched over verified TLS and run
   only with the hash or signature recorded for them (MG-REQ-0221, MG-REQ-0681, MG-REQ-0194). From phase 0.11 the Python
   that the person chose is not fetched by Mergus: the person answers for it, and what runs in it is confined (MG-REQ-0627,
   MG-REQ-0688).
8. A program the person lets in (phase 0.11): it has the permissions given and never what is kept for
   the person (MG-REQ-1469, MG-REQ-1471).

## 3. Attackers

| Attacker | Can | Cannot |
|---|---|---|
| A project author, also of a project somebody else opens | Write models, checks and Python; name an interpreter, until phase 0.11 | Run a program nobody allowed (MG-REQ-1068); read files or the network from a check (MG-REQ-0807) or from a Python model (MG-REQ-0688) |
| Another local user | Read files left readable to all | Read files of mode `0600` |
| A holder of the disk or a backup | Read every file Mergus wrote | Read encrypted raw without its catalog credentials |
| A compromised source | Send any value | Run code or change a query (bound parameters) |
| A web page open in the same browser | Send requests to the port of `mergus ui` | Get an answer or change anything (MG-REQ-1431) |
| A program let in, mistaken or deceived | What its permissions say (MG-REQ-1469) | Promote, roll back, delete, or read a secret (MG-REQ-1471) |
| A program running as the same user | Everything that user can, `mergus` included | Nothing Mergus can prevent; a copy of the audit log kept elsewhere shows it (MG-REQ-1071) |
| A network observer | See traffic | Read it, or pose as a server (MG-REQ-1052) |

## 4. Known gaps

The audit of 2026-12-14 (decision 0112, findings AUD-05, AUD-21 and AUD-23) found gaps against the disk holder
and the project author. MG-REQ-1063 closes its part in phase 0.10, and MG-REQ-1062 and MG-REQ-1064 to
MG-REQ-1066 theirs in phase 0.12. Until 0.12, whoever can read the raw catalog can read encrypted
raw: the README says so.

### MG-REQ-1061 · The threat model is kept current

A pull request that adds a file Mergus writes, a process it starts, a network connection, or
a value read from outside MUST update the tables of this section, or say in its body why it
adds no asset, boundary or attacker. A finding against this model is filed as a
`spec-defect` issue with the threat it answers.

- Kind: process
- Verify: review `threat-model`
- Decision: 0120

### MG-REQ-1062 · Data keys are wrapped by a key-encryption key

The keys that open encrypted raw and gold MUST NOT be readable from the catalog alone:

1. MG-REQ-1062.1: the catalog keeps each data key encrypted with a key-encryption key that
   the secret chain resolves (MG-REQ-1001), by default from the operating system keychain;
2. MG-REQ-1062.2: attaching the catalog file without the key-encryption key reads no data;
3. MG-REQ-1062.3: rotating the key-encryption key rewraps the data keys without rewriting
   the data files;
4. MG-REQ-1062.4: for the catalogs that Mergus keeps, the key-encryption key is the one that encrypts the whole file (MG-REQ-0534). In PostgreSQL
   the points above hold as far as MG-REQ-0535.5 says.

- Kind: behavior
- Phase: 0.12
- Verify: test `mg_req_1062_catalog_alone_opens_no_data`
- Decision: 0120, 0197

### MG-REQ-1063 · Local files are private to the running user

Every file and directory Mergus creates under `.mergus/`, the ops directory and a local
catalog MUST be readable and writable only by the running user: mode `0600` for files and
`0700` for directories, and on Windows an access list with the user alone. A run that finds
one of them readable by others fixes its mode and writes a warning.

- Kind: behavior
- Phase: 0.10
- Verify: test `mg_req_1063_local_files_are_private`
- Decision: 0120, 0173

### MG-REQ-1064 · Candidates and samples follow the encryption of their zone

A candidate MUST be encrypted when the zone it is published to is encrypted (MG-REQ-0515,
MG-REQ-1053), and removed once it is published or its run is abandoned. The failing-row
samples of the ops tables MUST be encrypted when raw is, or not written.

- Kind: behavior
- Phase: 0.12
- Verify: test `mg_req_1064_candidates_and_samples_encrypted`
- Decision: 0120

### MG-REQ-1065 · The audit log is append-only and keyed

The audit log of MG-REQ-1054 MUST be written one line at a time at the end of the file, never
rewritten:

1. MG-REQ-1065.1: a line that is not valid UTF-8 is a finding of `audit verify`, never
   replaced;
2. MG-REQ-1065.2: the writer waits for the log's lock at most 10 seconds, then fails like a
   transient storage failure (exit code 3);
3. MG-REQ-1065.3: each line also carries `mac`, the HMAC-SHA-256 of the line without `mac`
   under an audit key from the secret chain; `audit verify` checks it when the key resolves
   and reports a mismatch as `MG-1015`.

- Kind: behavior
- Phase: 0.12
- Verify: test `mg_req_1065_audit_log_append_only_keyed`
- Decision: 0120

### MG-REQ-1066 · The Python child is bounded

The Python child (MG-REQ-1003) MUST run in its own process group, within the time limit of
its step (MG-REQ-0739), with its standard output and standard error each capped at 16 MiB.
When it ends, fails or exceeds a limit, the whole group is stopped, grandchildren included.
Output past the cap is dropped and named in a warning. Its memory has a limit given by the operating
system, half of the machine's by default; past it the step fails with a typed error and Mergus goes on.

- Kind: behavior
- Phase: 0.12
- Verify: test `mg_req_1066_python_child_bounded`
- Decision: 0120
