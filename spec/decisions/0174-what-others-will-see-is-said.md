# 0174 · What others will see is said, the rest is not

- Status: accepted
- Date: 2026-12-25
- Amends: 0144, 0171
- Rules: MG-REQ-1442, MG-REQ-1451, MG-REQ-1467, MG-REQ-1474

## Context
The name of the environment stood at the top of each screen and "Publish" used it. The owner saw that a
person who makes a model without looking there does not know whether it is in production, and asked for a
way that is natural: not much information, and not everything implicit.

## Decision
Nobody chooses an environment to work. What a person makes is a draft that only they see, and Mergus
does not explain it further. The button that publishes says who will see the result, and names the
environment when there is one to review. With `prod` alone the word never appears.

The test for any other screen is the same: what only the person sees is done in silence; what others
will see is said once, when it is decided.

## Alternatives
- Asking for the environment on entering: a question with no answer for most people, and one more step.
- Working in `dev` by default: a copy of every source for each person, for who only wants to publish a file.
- The environment at the top only: what nobody looks at does not warn.

## Consequences
Publishing goes first to the environment of review when the project has one. The terminal does not
change: `prod` without `--env`.
