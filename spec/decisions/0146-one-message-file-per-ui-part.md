# 0146 · One message file per part of the UI

- Status: accepted
- Date: 2026-12-22
- Amends: 0132

## Context

One `ui.ftl` for the whole UI is changed by every issue that adds a section, so no two sections
could be built in parallel (MG-REQ-1714).

## Decision

The texts of the UI are in `locales/<language>/ui/<part>.ftl`: components, frame, and one file per
section (MG-REQ-1318.1). The check `messages` treats them like any other message file.

## Consequences

The issues of the sections share no message file.
