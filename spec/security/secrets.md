---
id: security-secrets
title: Secret references, resolution and handling in memory
crate: mergus-security
phase: "0.3"
status: draft
depends_on: [kernel, architecture-boundaries]
---

# Secrets

### MG-REQ-1001 · Resolution chain

A secret reference is `secret:<name>`, from phase 0.9 `{ secret = "<name>" }` (MG-REQ-1008), where `<name>` is a name of MG-REQ-0305. It MUST be
resolved by the first of these that answers:

1. MG-REQ-1001.1: the environment variable `MERGUS_SECRET_<NAME>`, where `<NAME>` is `<name>`
   in ASCII upper case; a variable that is set, even to an empty value, answers;
2. MG-REQ-1001.2: the operating system keychain (Keychain, Credential Manager, Secret
   Service), through the `Keychain` port, under the service `mergus` and the account `<name>`, from phase
   0.10 `<h>/<name>`, where `<h>` names the project (MG-REQ-0540). A secret is of one project: another
   one that uses the same name on that computer never gets it, and its error says to set its own. A
   project that was moved, copied or brought from elsewhere asks for its secrets again;
3. MG-REQ-1001.3: when neither answers, resolution MUST fail with a typed error that names
   the reference and both places looked at, and never a value.

Cloud secret manager plugins come after the MVP (`roadmap.md` section 4).

- Kind: behavior
- Verify: test `mg_req_1001_resolution_chain_order`
- Decision: 0031

### MG-REQ-1002 · Secrets cannot be printed

Secret values MUST be held in a type that cannot be printed, formatted, serialized or logged
(`secrecy`). Connection URLs MUST always be shown without password.

- Kind: behavior
- Verify: test `mg_req_1002_secret_type_never_displays`

### MG-REQ-1003 · Clean environment for Python

Before loading user Python code, the interpreter's process MUST start with an environment
from which every `MERGUS_SECRET_*` variable and every credential variable of known cloud SDKs
has been removed. Python steps receive only Arrow batches. From phase 0.10 the Python of a project gets the
environment of the person without the `MERGUS_SECRET_*` variables (MG-REQ-0006), and .1 and .2 end.

1. MG-REQ-1003.1: the environment is an allowlist: `PATH`, `LANG`, `LC_ALL`, `TZ`,
   `SYSTEMROOT`, `PROCESSOR_ARCHITECTURE`, `PROCESSOR_ARCHITEW6432`, `VIRTUAL_ENV`, and the
   variables Mergus sets: `PYTHONHASHSEED=0`, `PYTHONNOUSERSITE=1`, and `TMP`, `TEMP` and
   `TMPDIR` set to the child's working directory (MG-REQ-0679.4). On Windows the system also sets
   `LOCALAPPDATA` to the folder of the child's AppContainer (MG-REQ-0688.2);
2. MG-REQ-1003.2: the cloud SDK credential variables it is tested against are: `AWS_ACCESS_KEY_ID`,
   `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`, `AWS_SECURITY_TOKEN`,
   `AWS_WEB_IDENTITY_TOKEN_FILE`, `AWS_CONTAINER_CREDENTIALS_FULL_URI`,
   `AWS_CONTAINER_AUTHORIZATION_TOKEN`, `AZURE_CLIENT_SECRET`, `AZURE_CLIENT_CERTIFICATE_PATH`,
   `AZURE_CLIENT_CERTIFICATE_PASSWORD`, `AZURE_PASSWORD`, `AZURE_STORAGE_KEY`,
   `AZURE_STORAGE_CONNECTION_STRING`, `AZURE_STORAGE_SAS_TOKEN`,
   `GOOGLE_APPLICATION_CREDENTIALS`, `GOOGLE_OAUTH_ACCESS_TOKEN`, `CLOUDSDK_AUTH_ACCESS_TOKEN`,
   `CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE`, `PGPASSWORD` and `PGPASSFILE`.

- Kind: behavior
- Verify: test `mg_req_1003_python_env_has_no_credentials`
- Phase: 0.4
- Decision: 0051, 0149, 0155
- Depends: MG-REQ-0006

### MG-REQ-1004 · Doctor shows origins, never values

`mergus doctor` MUST show, for each secret reference, which link of the chain resolved it, and
never its value:

1. MG-REQ-1004.1: it lists every secret reference that the project's sources use
   (`connection`, `replica`), once each, sorted by name, with its origin: `environment
   MERGUS_SECRET_<NAME>`, `keychain mergus/<name>`, or `missing`;
2. MG-REQ-1004.2: no output, human or `--json`, contains a value or any part of one;
3. MG-REQ-1004.3: each missing reference is an error diagnostic `MG-1003` (exit code 1) whose
   fix is `mergus secret set <name>`. Every reference is reported in one pass. With no
   missing reference the command exits 0;
4. MG-REQ-1004.4: with `--json` it emits the events of the other read commands (`explain`,
   `ls`), and each missing reference as a `diagnostic` event, with the origins in `run_finished`
   (MG-REQ-0265). It reads the project and the keychain and changes nothing, so it takes no
   `--dry-run`.

- Kind: behavior
- Verify: test `mg_req_1004_doctor_shows_secret_origin`
- Decision: 0041

### MG-REQ-1005 · No .env files

Mergus MUST NOT read `.env` files.

- Kind: behavior
- Verify: test `mg_req_1005_dotenv_ignored`

### MG-REQ-1006 · Cloud credentials for object storage

Credentials of object storage that no secret reference names MUST come from federated
identity (OIDC) and the cloud's standard credential chain, never from a project file.

- Kind: behavior
- Verify: test `mg_req_1006_object_storage_uses_cloud_chain`
- Phase: 0.13
- Decision: 0031

### MG-REQ-1007 · mergus secret set

`mergus secret set <name>` MUST read the value from standard input, without echo when it is a
terminal, and store it in the keychain under the service `mergus` and the account of MG-REQ-1001.2, in the project
where it runs.
The value MUST NOT be accepted as an argument. It prints no value and exits 0 once stored:

1. MG-REQ-1007.1: the value is all of standard input with one trailing line ending (`\n` or
   `\r\n`) removed, so a value of several lines, such as a PEM key, is kept whole;
2. MG-REQ-1007.2: when standard input is a terminal, the value ends at the first line ending,
   and, unless `--json` is given (MG-REQ-1128), the prompt `Value of secret <name>: ` is
   written once to standard error;
3. MG-REQ-1007.3: an empty value is refused with `MG-1001` (exit code 1) and nothing is
   stored;
4. MG-REQ-1007.4: a keychain that cannot be written fails with `MG-1002` (exit code 1), whose
   fix names the platform keychain service; nothing else is stored instead;
5. MG-REQ-1007.5: a name that is not a lowercase identifier fails with `MG-1305`, and a
   second argument fails with `MG-1301`; no diagnostic ever contains the value.

- Kind: behavior
- Verify: test `mg_req_1007_secret_set_stores_in_keychain`
- Depends: MG-REQ-1001
- Decision: 0031, 0039

### MG-REQ-1009 · A secret value entered in the UI

The runtime MUST offer the operation of `mergus secret set` to its clients, so that a user
of the UI stores a secret value without a terminal. The value MUST be stored only in the
keychain (MG-REQ-1001.2) and written to no file:

1. MG-REQ-1009.1: the form of a source asks for a credential in a password field. Saving
   the form stores the value in the keychain under a name of MG-REQ-0305, by default the
   source's name, and writes only `{ secret = "<name>" }` in the source file (MG-REQ-1008).
2. MG-REQ-1009.2: no operation returns a secret value. The UI shows only whether a
   reference resolves and from where (MG-REQ-1004), and a new value replaces the old one
   unseen.
3. MG-REQ-1009.3: the value travels from the field to the runtime in the body of one
   request, over a local connection or verified TLS (MG-REQ-1052). It is in no address, no
   log, no event, no audit entry, no idempotency record and no ops table; the audit entry
   names the secret and the actor only.
4. MG-REQ-1009.4: inside a host, the field belongs to the Mergus piece and its value goes
   to the Mergus runtime only; the host receives neither the value nor the request body.
5. MG-REQ-1009.5: after saving, the form offers a connection check: Mergus opens the source
   read-only (MG-REQ-0429), closes it, and shows success or the typed error, with no part of
   the value. On a machine with no keychain the operation fails with `MG-1002` and names
   `MERGUS_SECRET_<NAME>` as the other way.

- Kind: behavior
- Verify: test `mg_req_1009_secret_set_from_the_ui`
- Phase: 0.11
- Decision: 0128
- Depends: MG-REQ-1007, MG-REQ-1405

### MG-REQ-1008 · A secret reference is a TOML table

From phase 0.9, a secret reference MUST be written as the inline table
`{ secret = "<name>" }`, with `<name>` a name of MG-REQ-0305, and resolved as MG-REQ-1001
resolves `secret:<name>`:

```toml
connection = { secret = "erp" }
auth = { bearer = { secret = "stripe_key" } }
```

1. MG-REQ-1008.1: a table with the key `secret` and any other key, or a value that is not a
   name, is a validation error with exit code 6 that names the file, the line and the key.
2. MG-REQ-1008.2: the string `secret:<name>` is deprecated: it keeps working with a warning,
   with the next free `MG-10xx` code, that shows the table form, and
   `mergus migrate --project` rewrites it (MG-REQ-1554). `validate`, `plan`, `run` and
   `backfill` give the warning, once per occurrence, located at its line. Phase 0.10 removes it
   (MG-REQ-1546.1).
3. MG-REQ-1008.3: every hint, message, template and file Mergus writes uses the table form, among them
   `mergus add source` (MG-REQ-1350.2) and the hint of MG-REQ-0320.
4. MG-REQ-1008.4: a secret reference MAY instead be the inline table `{ file = "<path>" }`
   (Ornis C6 DLV-6.4, `secret_reference: "file_table"`). The path is absolute, or relative to
   the directory of `project.toml`. The value is the whole content of that file, read as
   UTF-8, with one trailing line ending (`\n` or `\r\n`) removed. It is read only from that
   file, never from the chain of MG-REQ-1001. From phase 0.10 this form is for a server that an
   installer prepares: the path is absolute and, its links followed, outside the four parts of the project
   and of every place they name, or it is an error with the next free `MG-10xx` code and exit code 1 that
   says to take it out. Mergus writes no such file, and none is in a backup. The installer may have the
   operating system keep it encrypted and give it to Mergus alone, such as the credentials of systemd:
   Mergus reads its path as any other.
5. MG-REQ-1008.5: a file that is missing, cannot be read, is not UTF-8 or is empty after the
   line ending is removed is the error with the next free `MG-10xx` code and exit code 1,
   which names the reference's key and the path, and never any part of the content. `validate`
   reports it too (MG-REQ-1354). A table with `file` and any other key is the error of
   MG-REQ-1008.1.

- Kind: behavior
- Verify: test `mg_req_1008_secret_reference_table`
- Phase: 0.9
- Depends: MG-REQ-0320, MG-REQ-0383, MG-REQ-1001, MG-REQ-1546
- Decision: 0110
