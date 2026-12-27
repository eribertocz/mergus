# The texts of `mergus-security`: why a secret does not resolve (MG-REQ-1318).

security-secret-not-found = no se encontró el secreto `{ $reference }`: la variable de entorno `{ $variable }` no está definida y el llavero no tiene una entrada del servicio `{ $service }` y la cuenta `{ $account }`{ $failed ->
    [yes] { " " }({ $keychain })
   *[no] { "" }
  }
security-secret-file = el archivo de secreto `{ $path }` de la clave `{ $key }` { $problem }
security-file-missing = no existe
security-file-unreadable = no se puede leer: { $error }
security-file-not-utf8 = no es UTF-8
security-file-empty = está vacío
