---
id: ui-build
title: How the code of the UI is written, built, checked and shipped
crate: none
phase: "0.10"
status: draft
depends_on: [ui-integration, architecture-dependencies]
---

# Building the UI

| Need | Library | Why |
|---|---|---|
| Components | Lit | Web Components are the browser's own standard (MG-REQ-1403); small; used in any host |
| Code editor | Monaco | DuckDB SQL and Python, keyboard and screen reader; loaded only when a model opens |
| Rows | apache-arrow | Reads the Arrow IPC of the API |
| Text | @fluent/bundle | The message files of MG-REQ-1318 |
| Build | TypeScript, Vite | |
| Tests | Vitest, Playwright, axe-core | Units, browser, accessibility |

The map's layout, the charts and the design components are Mergus's own code: they are small,
and no library with the criteria of MG-REQ-0185 covers them within the size budget.

### MG-REQ-1435 · Where the UI code lives

The source of the UI MUST live in `ui/` at the root of the repository, in TypeScript with
`strict` on, with one folder per section under `ui/src/sections/`, the shared components in
`ui/src/components/`, and the types generated from the API in `ui/src/api/`, never edited by
hand. A section imports shared code and never another section. A library outside the table above
needs a change of this file.

- Kind: process
- Verify: check `ui`
- Decision: 0144

### MG-REQ-1436 · The UI is inside the binary

The built files MUST be embedded in the `mergus` binary, so that `mergus ui` works with no
internet and no other program installed:

1. MG-REQ-1436.1: `just ui` builds `ui/dist/`, which Git ignores. A build of Rust without it
   compiles and needs no Node; `mergus ui` then serves one page that says how to build it.
2. MG-REQ-1436.2: the release workflow builds `ui/dist/` once, gives the same files to every
   platform, and fails when a binary holds none or other files.
3. MG-REQ-1436.3: two builds of one commit give the same bytes; file names carry the hash of
   their content.
4. MG-REQ-1436.4: the embedded files are at most 6 MB compressed.

- Kind: process
- Verify: check `ui-embedded`
- Depends: MG-REQ-1406
- Decision: 0144

### MG-REQ-1437 · Libraries of the UI

The versions MUST be exact, with a committed lock file, installed with `npm ci` and with
install scripts off. The check `ui` fails on a license outside the list of MG-REQ-1746.1, on a
known vulnerability of high severity or worse in what ships, and on a package downloaded from
anywhere but the npm registry. The libraries that ship are in `NOTICES` and in the SBOM
(MG-REQ-1631). Libraries that only build or test may also use MPL-2.0.

- Kind: process
- Verify: check `ui`
- Depends: MG-REQ-1631
- Decision: 0144

### MG-REQ-1438 · The UI is tested in browsers

The check `ui` MUST run on every pull request that changes `ui/`, `mergus-http` or the API
document:

1. MG-REQ-1438.1: types, lint, unit tests, and the generated types equal to the document;
2. MG-REQ-1438.2: browser tests of the acceptance criteria against a real `mergus ui` on a demo
   project, in Chromium on each pull request, and in Chromium, Firefox and WebKit each night;
3. MG-REQ-1438.3: every screen, in both languages and in the four themes, has no violation of
   axe-core at level AA, and is walked with the keyboard alone;
4. MG-REQ-1438.4: the budgets: at most 200 KB compressed for the first screen, first content
   under 1 second and interaction under 200 ms (MG-REQ-1426), measured on the CI machine with
   the project of 10,000 models that the simulator generates. A regression over 10 % against
   the last release fails.

- Kind: process
- Verify: check `ui`
- Depends: MG-REQ-1426
- Decision: 0144
