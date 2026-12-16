# 0132 · English and Spanish for people, English for programs

- Status: accepted
- Date: 2026-12-16
- Context for: `cli/languages.md`, MG-REQ-1716, MG-REQ-0001, MG-REQ-1781, MG-REQ-1786,
  roadmap phases 0.10, 0.12 and 1.5, #740.

## Context
The specification had English only, with translations after the MVP (phase 1.5). The owner
decided that 1.0 ships in English and Spanish, that the code stays 100% English, and that the
Spanish documentation is always in step with the English one.

## Decision
- Text for people (UI, terminal, documentation) is in both languages. Text for programs
  (`--json`, events, contracts, journals, `ops`, alerts) is English and identical in any
  language; codes, commands and keys never change (MG-REQ-1320).
- Messages live in Project Fluent files, `locales/<language>/`, English as the source; the
  fixed Spanish vocabulary is Fluent terms (MG-REQ-1318).
- The language is a person's choice: `--lang`, `MERGUS_LANG`, the system's language; in the UI
  the host's, or a control in Settings. No project file holds it (MG-REQ-1319).
- A Spanish page records the hash of the English page it translates, and a check fails when
  they differ, so one pull request changes both (MG-REQ-1716). The same check covers messages
  and the error catalog.
- MG-REQ-0001 keeps the repository in English, with the translation files as its one
  exception.
- The rules are in phase 0.10 so that the UI is written on message files from its first
  screen; the documentation rule is in phase 0.12 with the documentation site.

## Alternatives rejected
- gettext `.po`: no named variables with plural and gender choice in one message, and weaker
  Rust support.
- A format of Mergus's own, or strings in a TOML file: invented, and without plural rules.
- The language in `project.toml`: two people of one team could not differ.
- Translating `--json` text: agents and tools would read two languages.
- Spanish documentation after 1.0: it would start behind and stay behind.

## Consequences
- Every existing terminal message moves to `locales/en/` in phase 0.10.
- Names the user wrote are shown as written. Labels per language in a semantic model are a
  matter for Menura and Apache Ossie, not specified here.
- Menura and Accipiter need no translation: they answer programs with stable codes. Ceyx, the
  host, chooses the language and gives it to the pieces of Mergus.
