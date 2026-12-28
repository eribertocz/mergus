# The texts of `mergus-upkeep`: why the upkeep of a project stops (MG-REQ-1318).

upkeep-older = `{ $path }` tiene el estado de { $found }, más antiguo que { $binary } de este binario; ejecuta antes `mergus migrate`
upkeep-newer = `{ $path }` tiene el estado de { $found }, más nuevo que { $binary } de este binario; usa un binario más nuevo
upkeep-unreadable = no se puede leer el proyecto: { $detail }
upkeep-unwritable = no se puede escribir `{ $path }`: { $message }
upkeep-state-version = la versión de estado { $version }
upkeep-ops-version = mergus_ops { $version }

upkeep-never-published = el entorno `{ $environment }` nunca publicó: no tiene un manifiesto actual
upkeep-no-previous = el entorno `{ $environment }` no tiene un manifiesto anterior al que volver: todos los anteriores a `{ $current }` fueron retirados, o no hay ninguno
upkeep-expired = el manifiesto anterior `{ $manifest_id }` se podía leer hasta { $readable_until }: sus datos pueden haber caducado, así que el puntero no puede volver a él
upkeep-moved = el puntero de `{ $environment }` se movió durante la vuelta atrás: ya no nombra `{ $expected }`

upkeep-manifest-chain = el manifiesto `{ $manifest }` del entorno `{ $environment }` rompe su cadena de hashes: { $reason }
upkeep-audit-chain = la línea { $line } del registro de auditoría `{ $file }` rompe su cadena de hashes: { $reason }
upkeep-place-missing = el lugar `{ $place }` falta en la copia: { $reason }
upkeep-no-path = `{ $path }` no existe
upkeep-location-outside = `{ $key }.location` nombra una ruta fuera de todos los lugares
upkeep-location-not-directory = `{ $key }.location` no es una carpeta
upkeep-path-outside = `{ $key }.{ $path }` nombra una ruta fuera de `{ $key }.location`
upkeep-cloud-gold = esta versión no puede leer los manifiestos de un gold `cloud`
upkeep-not-a-manifest = `{ $text }` no es un identificador de manifiesto
upkeep-index-malformed = el índice de copias de seguridad está mal formado
upkeep-fetch-extension = Ejecuta una vez en este equipo cualquier comando que lea el gold, que descarga la extensión a la caché, y luego verifica la copia de nuevo.
upkeep-version-unreadable = el manifiesto `{ $manifest }` fija una versión de la tabla `{ $table }` que la copia no puede leer: { $reason }
upkeep-not-a-snapshot = `{ $snapshot }` no es una instantánea de DuckLake
upkeep-no-gold = el proyecto no tiene gold
upkeep-no-cache = no hay una carpeta de caché desde la que cargar la extensión de DuckDB `ducklake`
upkeep-no-catalog = su catálogo no está en la copia
upkeep-no-attach-string = el catálogo de gold no tiene un texto de conexión
upkeep-extension-not-cached = la extensión de DuckDB `{ $name }` no está en la caché
upkeep-not-copied = `{ $path }` no se puede copiar: { $error }
upkeep-write-or-migrate = Escribe `{ $form }`, o ejecuta `{ $command }`.
upkeep-run-migrate = Ejecuta `{ $command }`, que las escribe.
upkeep-left = `{ $command }` deja esta lista como está; cámbiala a mano.
upkeep-old-secret = `{ $path }` línea { $line }: la clave `{ $key }` tiene una referencia de secreto en la forma obsoleta de texto; escribe `{ $form }`
upkeep-old-partition = `{ $path }` línea { $line }: la clave `{ $key }` tiene la forma obsoleta `<column>:<grain>`; escribe `{ $form }`
upkeep-old-value = `{ $path }` línea { $line }: la clave `{ $key }` tiene un valor en una forma obsoleta; escribe `{ $form }`
upkeep-old-checks = `{ $path }` línea { $line }: la clave `{ $model }.checks` es una lista de textos, una forma obsoleta; { $form }
upkeep-list-unread = no se pudo leer
upkeep-warnings-taken = `{ $model }.warnings` ya es una tabla: pasa a ella las entradas `warn` de la lista
upkeep-entries-apart = una tabla no puede contener juntas estas entradas: `{ $entries }`
upkeep-entry-not-valid = una de sus entradas no es válida; escribe `[<model>.checks]` con claves como `not_null = ["<column>"]`
upkeep-table-with = `[{ $model }.{ $name }]` con `{ $keys }`
upkeep-write-nothing = escribe `[{ $model }.checks]`, o nada, ya que la lista está vacía
upkeep-write-table = escribe { $table }
upkeep-write-tables = escribe { $first } y { $second }
upkeep-chain-unreadable = no se pueden usar los manifiestos del entorno `{ $environment }`: { $reason }
upkeep-at = `{ $path }`: { $error }
