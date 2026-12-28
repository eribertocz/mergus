# 0193 · A prediction is one more table

- Status: superseded by 0200
- Date: 2026-12-27
- Amends: 0187
- Rules: MG-REQ-0647, MG-REQ-0648, MG-REQ-0649

## Context
From 0.11 a Python model can train, keep and apply a trained model (MG-REQ-0628), and train again every so often (MG-REQ-0629). Nothing kept a worse one
from taking the place of a better one, nor told which one made a prediction, nor whether it was right. On 2026-12-27 the owner asked what
an ETL tool wants from machine learning, approved the flow of training, predicting and reviewing for 0.11, and asked for it to be well specified.

## Decision
1. Mergus writes ordinary models, which the person reads and changes. No option, file or engine exists only for predictions.
2. The training keeps the trained model that is better on the same later rows. It is the code that decides, not a test of the table: a test that
   fails blocks the publication of the whole run (MG-REQ-0803), and a worse training must not stop the sales of the day.
3. What is kept is what was measured, without training again on all the rows. Otherwise the one in use would have seen the rows it is next measured on.
4. The predictions are gold, in the schema of what they speak of. The training and the review are not published. The history is gold because a stored
   table that is not is dropped when it is not used for 30 days (MG-REQ-0526.5), and it could not be computed again.
5. Which file each result was computed with is recorded, for every file.

## Evidence
Tried on 2026-12-27 with Python 3.13, scikit-learn 1.10.0, Polars 2.2.0 and DuckDB 2.0.1, outside Mergus: a first training, the same rows again (equal
error, so equal model), and twice the rows (error 0.365 for the new one and 0.395 for the one in use on the same rows, 0.624 for the simple guess).
With no row later than those the one in use learned from, scikit-learn fails: hence MG-REQ-0648.4. Under the confinement of MG-REQ-0688 it is
tried by the test of MG-REQ-0626.

## Alternatives
- A schema `ml` for the predictions: it groups by technique, and who looks for a customer would not look there.
- A registry of trained models: `files/` keeps their versions already.

## Consequences
The model in use has not learned from the most recent fifth of the dates. The 1.6 row of the roadmap keeps the screens and the kinds without a known answer.
