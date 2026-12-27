# What the messages of every part share (MG-REQ-1318).

# After a name that does not exist: the closest one that does, when there is one.
terms-did-you-mean = { $suggested ->
    [yes] ; did you mean `{ $suggestion }`?
   *[no] { "" }
  }

## The terms of `spec/glossary.md`

-project = project
-source = source
-adapter = adapter
-extraction = extraction
-raw = raw
-changes-table = changes table
-model = model
-step = step
-part = part
-intermediate-table = intermediate table
-gold-table = gold table
-macro = macro
-preset-function = preset function
-parameter = parameter
-seed = seed
-history-table = history table
-watermark = watermark
-overlap = overlap
-lookback = lookback
-period = period
-token = token
-fingerprint = fingerprint
-plan = plan
-run = run
-gate = gate
-test = test
-contract = contract
-manifest = manifest
-pointer = pointer
-publication = publication
-environment = environment
-catalog = catalog
-journal = journal
-ops-tables = ops tables
-incident = incident
-secret-reference = secret reference
-writer-identity = writer identity
-owner = owner
