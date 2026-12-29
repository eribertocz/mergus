---
id: security-programs
title: Programs Mergus starts and values it shows
crate: mergus-security
phase: "0.10"
status: draft
depends_on: [security-threat-model, security-secrets, security-pii]
---

# Programs Mergus starts and values it shows

Opening a project somebody else wrote is safe: nothing of it runs before a person allows it, no
program receives a secret, and a personal value does not end in a log by accident.

### MG-REQ-1067 · No program receives a secret

Every program that Mergus starts MUST start without the `MERGUS_SECRET_*` variables and without the
credential variables of MG-REQ-1003.2. Menura and `uv` get only the allowlist of MG-REQ-1003.1,
and `uv` also the variables of the proxy, the certificates and the temporary folder, without which it
cannot download;
`git`, which needs the person's own configuration, gets the rest of the environment. The Python of a connection gets the secrets
of MG-REQ-0468.1 and no other.

- Kind: behavior
- Verify: test `mg_req_1067_child_programs_get_no_secret`
- Depends: MG-REQ-1003
- Decision: 0173

### MG-REQ-1068 · A project cannot choose what runs

No command MUST run a program because a project file names it:

1. MG-REQ-1068.1: `[python] interpreter` (MG-REQ-0682) is used, until phase 0.10, only when the environment variable
   `MERGUS_PYTHON` of the person or the installation names the same file, both with links resolved.
   Otherwise every command that would start it stops with its own next free `MG-10xx` code, exit code
   1, that names the file, says that the project asks to run it, and gives the two ways on: set the
   variable if the person trusts it, or remove the key to use the managed environment;
2. MG-REQ-1068.2: `validate`, `ls` and every command that does not compute a model never start it, and
   say that it is not allowed yet as a notice;
3. MG-REQ-1068.3: until phase 0.10, whatever interpreter is used, asking it for its versions runs under the
   confinement of MG-REQ-0688, as a model does.

From phase 0.10 no file of the project names an interpreter (MG-REQ-0627.2), and .1 goes with that key, as .3 does with
the confinement. The Python of a project from elsewhere runs only after a person allowed it on that computer (MG-REQ-0468.3).

- Kind: behavior
- Verify: test `mg_req_1068_project_cannot_choose_a_program`
- Depends: MG-REQ-0682, MG-REQ-0688
- Decision: 0173, 0187, 0201

### MG-REQ-1069 · Personal values are hidden on screen

A value of a column labelled `pii` (MG-REQ-1035), or of one the detector flags and nobody has
decided, MUST be written `•••` wherever Mergus prints values of rows: the example keys of
MG-REQ-0816.1, the rows of `preview` and `dev`, and the excerpts of an error:

1. MG-REQ-1069.1: the text around it stays useful: the test, the column, the counts and, for a
   file, the row number;
2. MG-REQ-1069.2: `--show-pii` shows them on that one call of `run`, `preview` or `dev`, only when
   the output is a terminal and `--json` is not given; otherwise it is refused with `MG-1301`. Its use is
   an audited action (MG-REQ-1055), without the values.
3. MG-REQ-1069.3: from phase 0.10 the text of an engine or of Python about a table with a personal column is replaced as MG-REQ-1038.2 says.

- Kind: behavior
- Verify: test `mg_req_1069_personal_values_hidden_in_output`
- Depends: MG-REQ-0816, MG-REQ-1035, MG-REQ-1055
- Decision: 0173, 0201

### MG-REQ-1070 · A secret file open to others is refused

`validate`, `doctor` and every command that reads a secret from a file MUST stop, with the next
free `MG-10xx` code and exit code 1, and use no value of it, when another user of the machine can read that
file, naming the file and the command that closes it, never its content. The administrator of the machine can
read any file: the documentation says it. On Windows it is an access list that lets
in anyone but the user, the system and the administrators.

- Kind: behavior
- Verify: test `mg_req_1070_open_secret_file_refused`
- Decision: 0173

### MG-REQ-1071 · A shortened audit log is noticed

From phase 0.13 every publication MUST write in its manifest the `sequence` and the hash of the last
line of
the audit log (MG-REQ-1054), as the optional member `audit`, and `audit verify` MUST report with
`MG-1015` a log that is missing, or shorter, or different at that line. Whoever can write both the log
and the manifests can still rewrite both: the guide says so, and that only a copy kept elsewhere,
where that person cannot write, protects from them. `audit verify` prints the last hash, to be kept there.

- Kind: behavior
- Phase: 0.13
- Verify: test `mg_req_1071_shortened_audit_log_detected`
- Depends: MG-REQ-1054, MG-REQ-1065
- Decision: 0173

### MG-REQ-1072 · Personal data is found also without raw

- Status: retired
- Reason: every source is loaded into raw, where the detector looks at it (MG-REQ-0466) (decision 0200).
- Kind: behavior
- Verify: test `mg_req_1072_detector_covers_sources_without_raw`
- Phase: 0.13

### MG-REQ-1073 · Parts of a secret are secrets

From phase 0.13 the redaction of MG-REQ-0145 MUST also cover the password and every credential
parameter inside a
connection string that is a secret, as written and percent-decoded, when they have 4 characters or
more.

- Kind: behavior
- Phase: 0.13
- Verify: test `mg_req_1073_password_inside_a_secret_redacted`
- Depends: MG-REQ-0145
- Decision: 0173
