# The texts of `mergus-security`: why a secret does not resolve (MG-REQ-1318).

security-secret-not-found = secret `{ $reference }` was not found: the environment variable `{ $variable }` is not set and the keychain has no entry of service `{ $service }` and account `{ $account }`{ $failed ->
    [yes] { " " }({ $keychain })
   *[no] { "" }
  }
security-secret-file = the secret file `{ $path }` of the key `{ $key }` { $problem }
security-file-missing = does not exist
security-file-unreadable = cannot be read: { $error }
security-file-not-utf8 = is not UTF-8
security-file-empty = is empty

security-malformed = model `{ $model }`: the `pii` entry of column `{ $column }` must hold exactly one of `none = true` or `allow = true`, and a non-empty `reason`
security-unknown-column = model `{ $model }`: the `pii` entry names the column `{ $column }`, which is not an output column of the model
security-missing = { $error }; run `mergus secret set { $name }`
security-too-short = secret `{ "{" } secret = "{ $detail }" { "}" }` is shorter than { $pii_key_min_bytes } bytes; run `mergus secret set { $detail }`
security-empty = secret `{ $reference }` was not stored: the value is empty
security-unwritable = secret `{ $reference }` cannot be stored in the keychain under service `{ $keychain_service }` and account `{ $reference2 }`: { $keychain }
security-secret-leak = internal error: { $invariant } does not hold: { $output } holds a secret value; it was not written

security-audit-not-json = it is not a valid JSON object
security-audit-number = its `{ $sequence }` is { $found } and the line before calls for { $expected_sequence }
security-audit-hash = its `{ $previous }` is not the hash of the line before: that line was edited, deleted or moved
security-wildcard = a `*` over `{ $table }`, whose own code is not followed
security-gold-pii = the gold column `{ $column }` is labelled `pii` and is not allowed
security-part-of-query = a part of its query
security-entry = pii = { "{" } { $column } = { "{" } { $decision } = true, reason = "<why>" { "}" } { "}" }
security-gold-pii-unfollowed = the gold column `{ $column }` is labelled `pii` and is not allowed: Mergus does not follow { $part }, so every column of the model takes the labels of all that it reads
security-entry-or-name = { $allow }; or, if the column is not personal, { $none }, or name the column by its table in a query that Mergus follows
security-audit-no-number = its `{ $sequence }` is missing and the line before calls for { $expected_sequence }
