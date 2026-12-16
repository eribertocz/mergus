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
- Text for people (UI, terminal, documentation) is in both languages. What is stored or sent
  (contracts, journals, `ops`, alerts) is English. In `--json` output only `message` and
  `hint` follow `--lang`; codes, commands, keys and every other member never change
  (MG-REQ-1320).
- The module that owns a message writes it in the language asked. A host passes the user's
  language and shows the answer; it translates nothing.
- Messages live in Project Fluent files, `locales/<language>/<crate>.ftl`, English as the
  source; code passes keys and variables, never text; the fixed Spanish vocabulary is Fluent
  terms; these files are the one exception to English in the repository (MG-REQ-1318).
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
- Translating `--json` text by the system's language: an agent would read two languages
  without asking. Only an explicit `--lang` does it.
- The host translating each module's errors by code: it would have to know every code of
  every module, and a new error would show in English until the host caught up.
- Spanish documentation after 1.0: it would start behind and stay behind.

## Consequences
- Every existing terminal message moves to `locales/en/` in phase 0.10.
- Names the user wrote are shown as written. Labels per language in a semantic model are a
  matter for Menura and Apache Ossie, not specified here.
- The owner wants the same in the other modules: Menura and Accipiter answer with their own
  messages in the language the caller asks (an option, `Accept-Language`), English by
  default; Ceyx, the host, chooses the language and passes it on.
