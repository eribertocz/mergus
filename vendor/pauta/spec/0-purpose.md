# Pauta 1 · Purpose

**Status: draft.** Everything can still change. It becomes final when the conditions in [GOVERNANCE.md](../GOVERNANCE.md) are met.

## Goal

A data model is written in a way that every tool understands the same: which tables it comes from, with what calculation, which columns it delivers and what they must satisfy.

## Scope

Tables go in, SQL or Python calculates, one table comes out.

The standard defines the shape of the files and which table belongs to each model. It works for any engine.

## What it is not

- It does not set schedules or order tasks other than calculating tables.
- It does not define connections, permissions or passwords.
- It does not cover endless streams of data.
- It does not correct the differences between engines. The engine decides what `7 / 2` gives.
- It does not manage experiments or versions of machine learning models. A calculation that trains or predicts does fit, if it receives tables and delivers one table.
- It is not a tool. The one in this repository is only a reference.

## Principles

They decide what enters the standard:

1. **It says which table comes out, not how or when it is calculated.** Two tools can take different paths to the same table.
2. **Tables go in, one table comes out.** No exceptions.
3. **The code stays pure.** It is normal SQL or Python, without templates or additions.
4. **Nothing in silence.** What cannot be met is rejected and explained. What nobody can detect, the standard says.
5. **A field enters only if it is needed.** It does not enter if the existing fields can do it, or if someone else's standard already solves it.
