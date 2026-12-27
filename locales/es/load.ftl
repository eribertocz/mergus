# The texts of `mergus-load` (MG-REQ-1318).

load-changed = el archivo `{ $file }` de la tabla `{ $table }` cambió mientras se leía; no se cargó nada de él, y la próxima ejecución lo lee de nuevo
load-incompatible = la columna `{ $column }` del archivo `{ $file }` es { $file_type }, que la columna raw `{ $column }` de tipo { $raw_type } no puede admitir sin pérdida
load-no-pii-key = una decisión de `[pii]` seudonimiza, y no se resolvió el secreto `{ "{" } secret = "pii_key" { "}" }`; ejecuta `mergus secret set pii_key`
load-missing-pii-column = la clave `{ $table }.{ $column }` de `[pii]` del origen `{ $source_name }` nombra la columna `{ $column }`, que el archivo `{ $file }` de la tabla `{ $table }` no tiene
load-not-files = la tabla `{ $table }` del origen `{ $source_name }` no es una tabla de un origen de archivos
load-cancelled = se canceló la carga
load-required-column = tabla { $source_name }.{ $table }: la columna { $column } parece personal ({ $kind }), pero es la { $role } de la tabla y no se puede retener; añade una de estas líneas bajo [pii] en sources/{ $source_name }.toml:
    "{ $table }.{ $column }" = { "{" } allow = true, reason = "<why>" { "}" }
    "{ $table }.{ $column }" = { "{" } none = true, reason = "<why>" { "}" }
load-no-zone = el plan lee tablas raw o semillas, y `project.toml` no declara `[{ $detail }]`
load-no-store = el modelo `{ $detail }` tiene `materialize = true`, que lo guarda en raw, y `project.toml` no declara `[raw]`
load-load-cancelled = se canceló la carga
load-load-no-pii-key = una decisión de `[pii]` seudonimiza, y no se resolvió el secreto `{ "{" } secret = "pii_key" { "}" }`; ejecuta `mergus secret set pii_key`
load-load-missing-pii-column = la clave `{ $table }.{ $column }` de `[pii]` del origen `{ $source_name }` nombra la columna `{ $column }`, que la tabla `{ $table }` no tiene en el origen
load-catalog-inside-project = el catálogo de { $zone } `{ $path }` está dentro de la carpeta del proyecto; contiene las claves de cifrado de { $zone }, así que ponlo en una carpeta fuera del proyecto, como `{ $suggestion }`
load-unencrypted-catalog = el catálogo de { $zone } `{ $catalog }` no está cifrado; Mergus nunca escribe { $zone } sin cifrar
load-repeated-key = la tabla `{ $table }` del origen `{ $source_name }` devolvió la clave `{ $key }` dos veces; no se escribió nada en raw
load-missing-connection = el catálogo de { $zone } `{ $secret }` se abrió sin el valor de su secreto
load-unverified-tls = el catálogo de { $zone } `{ $secret }` no se puede conectar: { $error }
load-rows = las filas de la tabla `{ $table }` no se pueden escribir en raw: { $error }
load-storage = falló el almacenamiento de raw: { $error }
load-registry = falló el registro de cargas `ops.loads`: { $error }
load-unclassified-pii = error interno: { $invariant } no se cumple: tabla { $source_name }.{ $table }: la columna { $column } parece personal o no se comprobó, no tiene una decisión de `[pii]` y estaba a punto de escribirse en raw; no se escribió
load-no-duckdb-text = DuckDB no devolvió ningún texto para `{ $column }`
load-no-duckdb-schema = DuckDB no dio ningún esquema
load-not-a-type = `{ $data_type }` no es un tipo de DuckDB
load-rounded = la columna `{ $raw }` contiene números enteros de más de 15 dígitos, que Excel ya había redondeado: { $cells }
load-became-text = la columna `{ $raw }` es VARCHAR, porque estas celdas no son { $kind } como las demás: { $odd }
load-held-column = tabla { $source_name }.{ $table }: la columna { $column } parece personal ({ $kind }) y no se cargó; añade una de estas líneas bajo [pii] en sources/{ $source_name }.toml:
    "{ $table }.{ $column }" = "block"
    "{ $table }.{ $column }" = "pseudonymize"
    "{ $table }.{ $column }" = {"{"} allow = true, reason = "<why>" {"}"}
    "{ $table }.{ $column }" = {"{"} none = true, reason = "<why>" {"}"}
load-passed-column = tabla { $source_name }.{ $table }: la columna nueva { $column } pasó el detector de datos personales
load-role-key = clave
load-role-incremental = columna incremental
load-role-deletes = columna de borrados
load-source-not-attached = error interno: el origen `{ $source_name }` no está conectado
load-stores-released = error interno: los almacenes de la ejecución están liberados
load-raw-not-attached = el catálogo de raw `{ $catalog }` no se puede conectar en modo de solo lectura: { $kind }
load-raw-not-read = el catálogo de raw `{ $catalog }` no se puede leer: { $kind }
load-attach-not-found = no se encontró
load-attach-no-extension = su extensión de DuckDB no está disponible
load-attach-not-encrypted = no está cifrado
load-attach-no-connection = falló la conexión
load-seed-line = semilla `{ $name }` ({ $path }), línea { $line }: { $reason }
load-seed = semilla `{ $name }` ({ $path }): { $reason }
load-not-utf8 = el archivo no es texto UTF-8
load-record-width = el registro tiene { $values } valores, y la semilla declara { $width } columnas
load-no-seed-batch = DuckDB no devolvió ningún lote para la semilla
load-quote-open = un valor entre comillas nunca se cierra
load-lacks-columns = { $file }: no tiene la columna `{ $columns }`; sus filas llevan NULL ahí
load-unread-sheet = { $file }: la hoja `{ $sheet }` contiene una tabla que nada lee; para añadirla a `{ $table }`, pon `sheet = { $line }`
load-ops-table = la tabla ops `{ $table }`
load-source-undeclared = el origen `{ $name }` no está declarado
load-no-ops-zone = el proyecto no tiene una zona ops
