---
id: model-predictions
title: Predictions
crate: mergus-runtime
phase: "0.10"
status: retired
depends_on: [model-files]
---

# Predictions

Mergus is no machine learning tool and has nothing that only a prediction uses (decision 0200). Who wants one writes it as any other model, with
the tables it reads by name, the files of `model/files.md` and the option `every`. The person answers for the learning.

### MG-REQ-0647 · A prediction is made of ordinary models

- Status: retired
- Reason: nothing special is written for predictions; they are ordinary models (decision 0200).
- Kind: behavior
- Verify: test `mg_req_0647_prediction_written_as_ordinary_models`

### MG-REQ-0648 · A trained model gives way only to one that is no worse

- Status: retired
- Reason: Mergus does not judge what a model learns; the person answers for it (decision 0200).
- Kind: behavior
- Verify: test `mg_req_0648_worse_trained_model_never_replaces`
