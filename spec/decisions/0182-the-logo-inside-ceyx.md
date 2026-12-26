# 0182 · Inside Ceyx the logo of Mergus takes the colors of Ceyx

- Status: superseded by 0183
- Date: 2026-12-26
- Amends: 0180
- Rules: MG-REQ-1427, MG-REQ-1480

## Context
Ceyx has a new identity, approved by the owner on 2026-12-26 and not yet in its `main`: its chapter 30, in its branch
`spec/first-figure`, with an indigo and a yellow. The owner wants the logo of Mergus to adapt to it.

## Decision
One drawing, two sets of colors. Alone, Petroleum and Coral; where Ceyx names the module, the indigo and the yellow of
its logo. Computed: the body has 6.0 on white and 6.9 on `#16191D`; the yellow beak has 1.7 on white, as the yellow of
the logo of Ceyx, so the word `mergus` is always beside it.

## Alternatives
- The own colors inside Ceyx: two brands on one screen, against MG-REQ-1480.
- No logo inside Ceyx, the rule until today: nobody sees which module prepared the data.
- The logo in the frame beside that of Ceyx: two logos compete, and the frame belongs to the host.

## Consequences
Nothing to build in 0.10. For 1.1 Ceyx must give the logo of a module a place, since its manifest carries only the name of an
icon; that request is not sent yet. The values are checked against the `main` of Ceyx before 1.1.
