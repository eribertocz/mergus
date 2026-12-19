# 0138 · Deliver to Ornis under its contract C6 1.0

- Status: accepted
- Date: 2026-12-19
- Context for: MG-REQ-1607, #783.

## Context
Ornis installs Mergus releases as they are and asks for them only through its delivery
contract C6 1.0 (#783). Its version 0.3.0 needs a C6 release of every module.

Most of C6 is already true of Mergus:
- keyless Sigstore signatures and CycloneDX SBOMs (MG-REQ-1607);
- static musl Linux binaries, which meet the glibc 2.34 floor of C6;
- a non-root image (MG-REQ-1608);
- closed configuration schemas (MG-REQ-0361) and listed exit codes.

The gaps are:
- the file names;
- SLSA provenance in each signature bundle;
- secrets read from a file;
- the release sheet;
- the declared state places with a backup method and its verification;
- the image file;
- the language key.

## Decision
The owner chose to deliver early, in steps, without breaking the theme of a version
(MG-REQ-1789) or the patch rule (MG-REQ-1794):
- **0.8**: the release files take C6's names, and each signature bundle carries SLSA
  Provenance version 1 (MG-REQ-1607). This touches only the release workflow.
- **0.9**:
  - secrets read from a file, as `{ file = "<path>" }`, with the table form of MG-REQ-1008
    that arrives in 0.9;
  - the release sheet;
  - state places declared, with the backup method `stopped_copy` and a command that verifies
    a copy;
  - the image file;
  - `ornis-delivery check` in the release workflow;
  - the logs of C6: with `--json`, standard output keeps the events (the result, MG-REQ-0260)
    and standard error carries the log lines of MG-REQ-1103, each with `message` and a level
    in C6's words (`warn`, not `warning`). `message` is the line's event name, never free text,
    so a log line still holds no row value.

  0.9 is the first release that declares C6 1.0, because a release sheet must not claim what
  the release does not do.
- **0.10**: the language key, with the languages of decision 0132.

Proposed to Ornis, and accepted there (eribertocz/ornis#22): the configuration file of C6 is the
project's `project.toml`, and the project directory is a declared state place, because a
Mergus project is a directory.

Rejected after reading C6: the `--json` event stream as the logs. A tool writes its logs to
standard error, and every line needs `timestamp`, `level` and `message`. The events go to
standard output and lack `level` and `message`, so they do not meet that. The log lines of
MG-REQ-1103 do, once they gain `message` and C6's level words.

## Consequences
- The README's verification steps change with the file names.
- Moving the release workflow to another path must be told to Ornis first (its DLV-4.3).
