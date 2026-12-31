# The texts of `mergus-load` (MG-REQ-1318).

load-changed = el archivo `{ $file }` de la tabla `{ $table }` cambió mientras se leía; no se cargó nada de él, y la próxima ejecución lo lee de nuevo
load-incompatible = la columna `{ $column }` del archivo `{ $file }` es { $file_type }, que la columna raw `{ $column }` de tipo { $raw_type } no puede admitir sin pérdida
load-no-pii-key = una decisión de `[pii]` seudonimiza, y no se resolvió el secreto `{ "{" } secret = "pii_key" { "}" }`; ejecuta `mergus secret set pii_key`
load-missing-pii-column = la clave `{ $table }.{ $column }` de `[pii]` del origen `{ $source_name }` nombra la columna `{ $column }`, que el archivo `{ $file }` de la tabla `{ $table }` no tiene
load-not-files = la tabla `{ $table }` del origen `{ $source_name }` no es una tabla de un origen de archivos
load-cancelled = se canceló la carga
load-required-column = tabla { $source_name }.{ $table }: la columna { $column } parece personal ({ $kind }), pero es la { $role } de la tabla y no se puede retener; añade una de estas líneas bajo [pii] en code/sources/{ $source_name }.toml:
    "{ $table }.{ $column }" = { "{" } allow = true, reason = "<why>" { "}" }
    "{ $table }.{ $column }" = { "{" } none = true, reason = "<why>" { "}" }
load-load-cancelled = se canceló la carga
load-load-no-pii-key = una decisión de `[pii]` seudonimiza, y no se resolvió el secreto `{ "{" } secret = "pii_key" { "}" }`; ejecuta `mergus secret set pii_key`
load-load-missing-pii-column = la clave `{ $table }.{ $column }` de `[pii]` del origen `{ $source_name }` nombra la columna `{ $column }`, que la tabla `{ $table }` no tiene en el origen
load-repeated-key = la tabla `{ $table }` del origen `{ $source_name }` devolvió la clave `{ $key }` dos veces; no se escribió nada en raw
load-missing-connection = el catálogo del almacén `{ $secret }` se abrió sin el valor de su secreto
load-rows = las filas de la tabla `{ $table }` no se pueden escribir en raw: { $error }
load-storage = falló el almacenamiento de raw: { $error }
load-registry = falló el registro de cargas `mergus.loads`: { $error }
load-unclassified-pii = error interno: { $invariant } no se cumple: tabla { $source_name }.{ $table }: la columna { $column } parece personal o no se comprobó, no tiene una decisión de `[pii]` y estaba a punto de escribirse en raw; no se escribió
load-no-duckdb-text = DuckDB no devolvió ningún texto para `{ $column }`
load-no-duckdb-schema = DuckDB no dio ningún esquema
load-not-a-type = `{ $data_type }` no es un tipo de DuckDB
load-rounded = la columna `{ $raw }` contiene números enteros de más de 15 dígitos, que Excel ya había redondeado: { $cells }
load-became-text = la columna `{ $raw }` es VARCHAR, porque estas celdas no son { $kind } como las demás: { $odd }
load-held-column = tabla { $source_name }.{ $table }: la columna { $column } parece personal ({ $kind }) y no se cargó; añade una de estas líneas bajo [pii] en code/sources/{ $source_name }.toml:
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
load-attach-not-found = no se encontró
load-attach-no-extension = su extensión de DuckDB no está disponible
load-attach-no-connection = falló la conexión
load-seed-line = semilla `{ $name }` ({ $path }), línea { $line }: { $reason }
load-seed = semilla `{ $name }` ({ $path }): { $reason }
load-not-utf8 = el archivo no es texto UTF-8
load-record-width = el registro tiene { $values } valores, y la semilla declara { $width } columnas
load-no-seed-batch = DuckDB no devolvió ningún lote para la semilla
load-quote-open = un valor entre comillas nunca se cierra
load-lacks-columns = { $file }: no tiene la columna `{ $columns }`; sus filas llevan NULL ahí
load-unread-sheet = { $file }: la hoja `{ $sheet }` contiene una tabla que nada lee; para añadirla a `{ $table }`, pon `sheet = { $line }`
load-source-undeclared = el origen `{ $name }` no está declarado
load-marks-table = la tabla del almacén `{ $table }`
load-no-room = la tabla `{ $table }` de la fuente `{ $source_name }` necesita unos { $needed } MB en `{ $folder }` hasta estar en el almacén, y ese disco tiene { $free } MB libres: faltan { $missing } MB; no se leyó nada
load-parts = lo leído no se pudo guardar en la carpeta de trabajo: { $error }
