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
