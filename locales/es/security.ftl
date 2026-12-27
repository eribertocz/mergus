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

security-malformed = modelo `{ $model }`: la entrada `pii` de la columna `{ $column }` tiene que contener exactamente uno de `none = true` o `allow = true`, y un `reason` no vacío
security-unknown-column = modelo `{ $model }`: la entrada `pii` nombra la columna `{ $column }`, que no es una columna del resultado del modelo
security-missing = { $error }; ejecuta `mergus secret set { $name }`
security-too-short = el secreto `{ "{" } secret = "{ $detail }" { "}" }` tiene menos de { $pii_key_min_bytes } bytes; ejecuta `mergus secret set { $detail }`
security-empty = el secreto `{ $reference }` no se guardó: el valor está vacío
security-unwritable = el secreto `{ $reference }` no se puede guardar en el llavero con el servicio `{ $keychain_service }` y la cuenta `{ $reference2 }`: { $keychain }
security-secret-leak = error interno: { $invariant } no se cumple: { $output } contiene el valor de un secreto; no se escribió

security-audit-not-json = no es un objeto JSON válido
security-audit-number = su `{ $sequence }` es { $found } y la línea anterior pide { $expected_sequence }
security-audit-hash = su `{ $previous }` no es el hash de la línea anterior: esa línea se editó, se borró o se movió
security-wildcard = un `*` sobre `{ $table }`, cuyo propio código no se sigue
security-gold-pii = la columna gold `{ $column }` lleva la etiqueta `pii` y no está permitida
security-part-of-query = una parte de su consulta
security-entry = pii = { "{" } { $column } = { "{" } { $decision } = true, reason = "<why>" { "}" } { "}" }
security-gold-pii-unfollowed = la columna gold `{ $column }` lleva la etiqueta `pii` y no está permitida: Mergus no sigue { $part }, así que cada columna del modelo toma las etiquetas de todo lo que lee
security-entry-or-name = { $allow }; o, si la columna no es personal, { $none }, o nombra la columna por su tabla en una consulta que Mergus siga
security-audit-no-number = falta su `{ $sequence }` y la línea anterior pide { $expected_sequence }
