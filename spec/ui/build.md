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
| Components | Lit | Small (6 KB), on the browser's own components, works under the policy of the frame |
| Code editor | CodeMirror 6, with its SQL and Python languages | 168 KB; works under the policy of the frame |
| Long lists | @tanstack/virtual-core | The one Ceyx uses |
| Text | @fluent/bundle | The message files of MG-REQ-1318 |
| Icons | Lucide, copied as SVG files at build time | The names of Ceyx's icons, with no package at run time |
| Typefaces | Fontsource: Space Grotesk, Inter, JetBrains Mono | In the binary, so it works with no internet |
| API types | openapi-typescript | Written from the OpenAPI document |
| Message checks | Ajv, compiled at build time | No `eval`, which the policy forbids |
| Build | TypeScript, Vite | |
| Code checks | ESLint with typescript-eslint and eslint-plugin-lit; Prettier | |
| Tests | Vitest, Playwright, axe-core | Units, browser, accessibility |

The map's layout, the charts, the design components, the navigation between screens and the state
of a page are Mergus's own code: they are small, and no library with the criteria of MG-REQ-0185
covers them within the size budget. Numbers, dates and plurals use the browser's own `Intl`.

Monaco was rejected: its core alone is 724 KB compressed against the 300 KB a piece may weigh, and
it needs workers and style elements, which the frame forbids. apache-arrow was rejected: the host
relays text, and rows come as typed JSON.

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
install scripts off, and Node.js is the version of `ui/.node-version`, a long-term one. The check `ui` fails on a license outside the list of MG-REQ-1746.1, on a
known vulnerability of high severity or worse in what ships, and on a package downloaded from
anywhere but the npm registry. The libraries that ship are in `NOTICES` and in the SBOM
(MG-REQ-1631). Libraries that only build or test may also use MPL-2.0,
and typefaces, and nothing else, may use OFL-1.1, with their license text in `NOTICES`.

- Kind: process
- Verify: check `ui`
- Depends: MG-REQ-1631
- Decision: 0144, 0147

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
   the last release fails;
5. MG-REQ-1438.5: the browsers supported are the last two versions of Chrome, Edge, Firefox and
   Safari. An older one shows a page that says so, never a blank one.

- Kind: process
- Verify: check `ui`
- Depends: MG-REQ-1426
- Decision: 0144
