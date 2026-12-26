# 0183 · The brand of Mergus: three layers and one cyan

- Status: accepted
- Date: 2026-12-26
- Supersedes: 0180, 0181, 0182, and the palette of 0177
- Rules: MG-REQ-1427, MG-REQ-1480, MG-REQ-1481

## Context
The logo of 0180 was the head of a merganser made of streams. The owner brought another identity on 2026-12-26, with
its drawings, its colors and their contrasts, and approved it as the final one.

## Decision
- **The logo is what Mergus does.** Loose dots, a dot and a short bar, a whole bar: raw, intermediate and gold,
  which the owner reads in it, and extract, load and transform. The color is only in gold, the layer that is
  published. The files are those the owner gave, byte for byte.
- **One cyan over cool grays.** Both scales are made in OKLCH, with the hues 232 and 230:
  Cyan: 50 `#EEF9FF`, 100 `#D5F0FF`, 200 `#ACE2FF`, 300 `#75D1FF`, 400 `#10BFFF`, 500 `#05A6DE`, 600 `#028CBC`,
  700 `#007199`, 800 `#025A7B`, 900 `#0F4359`, 950 `#0B2A39`.
  Gray: 0 `#F7FBFC`, 100 `#EFF4F7`, 200 `#DCE4E9`, 300 `#C1CDD3`, 400 `#99A7AF`, 500 `#72838C`, 600 `#506169`, 700
  `#2A3B43`, 800 `#1A2930`, 900 `#111E24`, 950 `#061015`.
- **Names.** `logo-dots` and `logo-bar` take the place of the two tokens of the first logo. `bar-mark` of the brand
  document is `bar-selected-mark` here.
- **It does not move**, since the motion of 0181 was drawn for the first logo. Its two places stay.
- **Not inside Ceyx.** Its name in text is enough: one brand on a screen, and nothing to ask of Ceyx.
- **High contrast** takes the next step of the scale, 7.6 and 10.7 with the text on the button.

Computed on 2026-12-26: every pair of the brand document has the contrast it says. In OKLab the cyan is far from
the four state colors of Ceyx (0.16 or more), which was not tried with color blindness; the icon and the word say
the state. It is almost the color 8 of the charts of Ceyx (`#0DC0F0`), so it is not a color for data.

## Alternatives
- The logo of 0180: closer to the name, and it says less of the product.
- The logo of Mergus inside Ceyx in the colors of Ceyx (0182): two brands on one screen.

## Consequences
#853 draws the logo and the palette again before it is merged. Still open: whether the logo is like a registered mark,
to look at before 0.10.0 is published, and a motion for this logo, which would need the yes of the owner.
