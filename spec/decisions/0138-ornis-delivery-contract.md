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

## Rules of 0.9 (2026-12-20)
- MG-REQ-1629: the release sheet. Kind `tool`; commands `version`, `check_configuration`
  (`validate`), `verify_backup` and `migrate`; no `serve`.
- MG-REQ-1630: `ornis-delivery check` in the release workflow, with a pinned and verified Ornis
  release; a finding blocks publication.
- MG-REQ-1550: the declared state places, and the new key `cache.location`.
- MG-REQ-1551: `mergus backup verify <directory>` checks a stopped copy.
- MG-REQ-1552: `mergus migrate` migrates 0.8 state, resumes and is idempotent.
- MG-REQ-1008.4 and .5: secrets read from a file.
- MG-REQ-1354: `--version`, `--project-file`, and `validate` reading secret files.
- MG-REQ-1128, with MG-REQ-1103.1 and MG-REQ-1007.2 changed: with `--json`, standard error
  holds only log lines, with `message` and the level `warn`.

Changed from the decision above: 0.9 declares no `serve`, because `mergus ui` and a
long-running mode come later. C6 then asks for no image file, so 0.9 attaches none. The image
of MG-REQ-1608 stays, and the image file comes with the version that declares `serve`
(Ornis OPEN-13).

Answered by Ornis on 2026-12-20 (#783), all three as Mergus proposed: the place that is the
directory of the configuration file has `configuration_key` `null` (MG-REQ-1550.4); a stopped
copy given as `{source}` holds one directory per durable place, named as in `state`
(MG-REQ-1551.1); the archive is `ornis-<version>-linux-x86-64.tar.gz` with its
`.sigstore.json` bundle and the sums file, checked with the identity of C6 DLV-14.12
(MG-REQ-1630.2). Mergus also adds the `{ file = "<path>" }` secret reference (MG-REQ-1008.4).
- C6 precisions of 2026-12-20 (Ornis DLV-3.5 and DLV-4.5, ornis#60): an archive holds `LICENSE`
  and `NOTICES`, and every SBOM component names its license in SPDX. Mergus writes it as
  MG-REQ-1631, built in 0.9 with the release sheet (#794). The 0.8 archives keep `NOTICE`,
  because the delivery check first runs in 0.9. `NOTICES` holds the third-party notices that
  the licenses of the linked crates require, which the 0.8 `NOTICE` does not.
