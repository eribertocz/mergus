# 0177 · The UI, ready to build

- Status: accepted; superseded in part by 0183 (the palette)
- Date: 2026-12-26
- Amends: 0111, 0138, 0144, 0171
- Rules: MG-REQ-0117, MG-REQ-0124, MG-REQ-0126, MG-REQ-0167, MG-REQ-1319, MG-REQ-1427, MG-REQ-1447, MG-REQ-1448, MG-REQ-1478, MG-REQ-1479, MG-REQ-1480, MG-REQ-1481, MG-REQ-1630

## Context
The review of phase 0.10 before its first line of code found: a palette with names and no values; two
sections of the navigation, Connections and Models, with no rule; paths of the API that screens need and no
table named; `xtask` and `mergus-runtime` a few lines under the limit of MG-REQ-0117, with the whole UI still
to come; and tests of the UI, in TypeScript, that the traceability report does not see.

## Decision
- **Palette.** The owner chose it on 2026-12-26 among six, on the same screen. It is the bird: a dark head with a
  green shine, a pale salmon breast, a red bill. One hue of petroleum serves both themes. Red, amber and green
  are left to the states, which are Ceyx's. Coral stays in the logo, because on a screen it reads as a failure.
  It is Mergus on its own: inside the Ornis platform the host gives the colors (owner, 2026-12-26).
- **Motion.** The owner asked for a premium feel, smooth and subtle. It is a rule with one curve, two times and
  a measure of frames, so that it is checked and not only wished.
- **Connections and Models** are two lists, written in `ui/lists.md` from the approved prototype.
- **Four crates.** `mergus-command` takes out of `mergus-runtime` the table of commands, the arguments and their help.
  The new work of the UI goes in `mergus-explore` and `mergus-intake`, below the command API, which keeps
  one thin function for each. `mergus-repo` takes out of `xtask` the reading of the repository.
- **Bands** divide the layers of the map (owner, 2026-12-25). Language is chosen in the frame. Settings leads
  to the column in Data, so that a decision is taken in one place.
- `ornis-delivery` is pinned at 0.2.2.

## Alternatives
- Graphite and salmon without green: sober, and further from the bird.
- Teal and mint, or a coral button: the first is near "up to date" and its button is hard to read; the second
  looks like a failure.
- Raising the limit of lines: MG-REQ-0117 forbids it for one crate.
- A library that writes `.xlsx`: three XML parts written as rows arrive need none.

## Consequences
The first issues of 0.10 create `mergus-repo` and `mergus-command` before anything grows. Moving code changes no
output (MG-REQ-0116.4).
