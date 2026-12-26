# 0188 · The logo repeats while the project opens

- Status: accepted
- Date: 2026-12-26
- Rules: MG-REQ-1427

## Context
The logo formed once while `mergus ui` opened, and stayed. The owner saw it on 2026-12-26 and asked what an old computer shows, where
opening takes longer than the 2.4 seconds of the drawing: a still logo looks like a program that stopped.

## Decision
The logo that forms repeats, the same one as in the first load of a new project. The file that forms once goes.

## Alternatives
- Once, then a turning circle: two signs for one wait.

## Consequences
One moving logo in all of Mergus. Nothing changes on a computer that opens in less than 500 ms, or for a person who asked for less motion.
