# mergus-security architecture

## Main types

| Type | Role |
|---|---|
| `Reference` | A secret reference: a `Name(SecretRef)` or a `File` (MG-REQ-1008) |
| `SecretPlaces` | Where a `Reference` is read from: the environment, the keychain, the files and the project root; its `resolve` and `origin` take the key that holds the reference |
| `SecretRef` | A reference `{ secret = "<name>" }`; gives the name and the variable `MERGUS_SECRET_<NAME>` |
| `resolve` | The resolution chain of MG-REQ-1001: variable, then keychain |
| `store` | Writes a value into the keychain entry of a reference (MG-REQ-1007) |
| `origin` | The same chain as `resolve`; returns the link that answered, never the value (MG-REQ-1004) |
| `SecretOrigin` | `Environment` (the variable), `Keychain` (the account) or `File` (the path): shown as `doctor` prints it |
| `check` | The checks of `store`, without writing: for `secret set --dry-run` |
| `StoreError` | `Empty` (`MG-1001`) or `Unwritable` (`MG-1002`): the reference, never a value |
| `KEYCHAIN_SERVICE` | `mergus`, the keychain service of every secret |
| `SecretError` | `NotFound` (`MG-1003`): the reference and both places looked at; `File` (`MG-1018`): the key and the path; never a value |
| `python_command` | The `ProcessCommand` of the Python process: `clear_env` and an allowlisted environment, so no secret or cloud SDK credential (MG-REQ-1003, MG-REQ-0006) |
| `detect`, `detect_name`, `detect_sample` | The PII detector of MG-REQ-1032: column name keywords in English, Spanish and Portuguese, then patterns on a borrowed sample |
| `PiiKind` | What the detector names a column: email, phone, document, IBAN, card, name, address |
| `NormalForm` | `Text`, `Email` or `Digits`: how a value is normalized before hashing (MG-REQ-1033.2) |
| `PiiKey`, `pii_key` | The pseudonym key: the secret `pii_key`, at least 32 bytes; `pseudonym` is hex HMAC-SHA256 |
| `sign` | The `X-Mergus-Signature` of an alert: `sha256=` and the hex HMAC-SHA256 of its bytes (MG-REQ-1124.3) |
| `PiiKeyError` | `Missing` or `TooShort`, both `MG-1003` with the fix `mergus secret set pii_key` |
| `verify_audit`, `AuditCheck`, `AuditFinding` | Walks the hash chain of the audit log and finds every line that breaks it (MG-REQ-1054.4) |
| `line_hash`, `next_link`, `FIRST_PREVIOUS` | The `previous` of a line, and the `sequence` and `previous` of the next line (MG-REQ-1054.2) |
| `SecretString`, `ExposeSecret` | Re-exported from `secrecy`: the value, read only through `expose_secret` |

## Data flow

1. A caller parses the text of a reference with `Reference::parse`, or a name with
   `SecretRef::parse`, which accepts only valid names. A file goes through `SecretPlaces`,
   which reads it, gives its value to the `Witness` and never tries another place.
2. It calls `resolve` with the `Environment` and `Keychain` ports of its wiring.
3. `resolve` reads the variable; a set variable answers at once, wrapped in `SecretString`.
4. Otherwise it reads the keychain entry of service `mergus` and account `<name>`; an entry
   answers, wrapped in `SecretString`.
5. Otherwise it returns `SecretError::NotFound`. A keychain that failed keeps its port error,
   which carries no value.

`origin` runs the same private chain and keeps only the `SecretOrigin` of the link that
answered; the value is dropped inside the crate and never returned.

`store` refuses an empty value, then calls `Keychain::set` with the service `mergus` and the
name. A port error becomes `StoreError::Unwritable`; nothing else is tried.

`python_command` reads `PATH`, `LANG`, `LC_ALL`, `TZ`, `SYSTEMROOT`,
`PROCESSOR_ARCHITECTURE`, `PROCESSOR_ARCHITEW6432` and `VIRTUAL_ENV` with
`Environment::var`, keeps those that are set, adds `PYTHONHASHSEED=0`, `PYTHONNOUSERSITE=1`
and `TMP`, `TEMP` and `TMPDIR` set to the work directory it is given, and returns them sorted
by name, as the `env` of a command with `clear_env` set. No other variable is read, and the
list is never exposed without the command.

`detect` tries the name first. The name is split into lower-case tokens at separators and
case changes, accents folded; a keyword matches as a run of tokens, earlier kinds first.
Without a name match, `detect_sample` trims the sampled values, skips empty ones and names
the first of email, card (Luhn), IBAN (mod 97) and phone that at least half of them match.
Nothing is kept after the call.

`pii_key` resolves `{ secret = "pii_key" }` through `resolve` and checks its length. `pseudonym`
normalizes the `VARCHAR` text by its `NormalForm`, computes HMAC-SHA256 with the key bytes
and returns 64 lowercase hex characters; `None` stays `None`.

`verify_audit` reads the log line by line. A line that is not a JSON object is a finding;
otherwise its `sequence` must be one more than the line before's (1 for the first) and its
`previous` the `sha256:` hash of the bytes of the line before (64 zeros for the first). The
next line is always checked against the bytes of the line before, so an edit, a deletion or
a move is found where the chain breaks, and every break is reported.

## Dependencies

- `mergus-ports`, without the feature `real`: the `Environment` and `Keychain` traits.
- `mergus-project`: `is_valid_name`, the name rule of MG-REQ-0305.
- `secrecy`, without the feature `serde`: `SecretString`.
- `thiserror`: derives `SecretError` and `PiiKeyError`.
- `hmac` and `sha2`: HMAC-SHA256 of pseudonyms (MG-REQ-1033.3), SHA-256 of audit lines.
- Dev-dependencies on `mergus-sim`, for the simulated ports, on `serde`, to check that a
  value cannot be serialized, and on `mergus-ports` with the feature `real`, to run a real
  `python3` with the clean environment when one is installed.
