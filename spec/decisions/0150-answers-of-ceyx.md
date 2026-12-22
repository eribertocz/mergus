# 0150 · What Ceyx answered about hosting the pieces

- Status: accepted
- Date: 2026-12-22
- Amends: 0147

## Context

The specification author of Ceyx answered 14 questions, based on its commit `0dd8a8e`. The owner
carried the answer. Some of it is not written in Ceyx yet, and nothing here is built on that part.

## Decision

- The answers change MG-REQ-1433.6, 1440, 1441.4, 1456.4 and 1457: four permissions, references
  encoded as Ceyx asks, messages of 256 KiB, a route of at most 512 characters, one stream that
  may end at any time, and the editor as a route of `map` instead of a section.
- The contracts of Ceyx may change before its 1.0 while `contract_version` stays `1.0.0`. The
  copied files are compared by their hashes at each release of Ceyx, and a change needs a
  decision here.
- For 1.1: the keys are read at `<iss>/.well-known/ceyx-keys`, with `<iss>` from the configuration
  of Mergus and never from the statement. An unknown `kid` makes Mergus read them again, with a
  limit on how often. The server checks at every action the permissions that the statement lists.

## Not written in Ceyx yet

- Before its 0.17.0: a message limit that does not count the bodies of a request and an answer;
  limits of silence and duration for a stream; signed statements in the test kit.
- Before its 0.19.0: a manifest field that names the path that lists the tree of the workspace.
- After its 0.17.0, with no date: choosing and saving a file, and a message `copy`.

## What Mergus sends to Ceyx

The result of the pieces in Firefox and WebKit, fonts and copy included, from the nightly run of
phase 0.10; and the compressed size of `map` with the editor, from phase 0.11.
