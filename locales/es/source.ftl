# The texts of `mergus-source` (MG-REQ-1318).

source-source-incident = la extracción del origen `{ $source_name }` se detuvo tras { $failures } fallos seguidos al leer la tabla `{ $table }`; no se reintenta hasta el próximo disparo. Último fallo: { $last }
source-engine-mismatch = el origen `{ $source_name }` declara el motor `{ $declared }`, pero el motor que responde es `{ $detected }`
source-password = el libro `{ $file }` tiene una contraseña; ábrelo en Excel, quita la contraseña y guárdalo
source-not-a-workbook = el archivo `{ $file }` no es un libro de Excel: contiene { $holds }; guárdalo desde Excel como `.xlsx`, o déjalo fuera de `path`
source-no-value = { $count ->
        [one] 1 celda no tiene
       *[other] { $count } celdas no tienen
    } valor: { $cells }; { $fix }
source-unfit = { $count ->
        [one] 1 celda no cabe
       *[other] { $count } celdas no caben
    } en el tipo de la columna: { $cells }; no se cargó ninguna fila del archivo
source-several-sheets = varias hojas de `{ $file }` contienen una tabla; elige con una de estas líneas: { $sheets }
source-missing-sheet = `{ $file }` no tiene una hoja `{ $sheet }`; tiene { $sheets }
source-no-header = ninguna fila de la hoja `{ $sheet }` de `{ $file }` es el encabezado de una tabla; pon `header_row` o `range`. Sus primeras filas:{ $rows }
source-missing-required = la hoja `{ $sheet }` de `{ $file }` no tiene la columna `{ $column }`, que nombra `required`; tiene { $columns }
source-nothing-shared = `{ $file }` no comparte ninguna columna con su tabla, que tiene { $table }; el archivo tiene { $columns }. Sácalo de `path`, o dale una tabla propia
source-malformed = no se puede leer el archivo `{ $file }`: { $message }; no se cargó ninguna de sus filas
source-encrypted = el archivo Parquet `{ $file }` está cifrado; Mergus no lee Parquet cifrado
source-unknown = la propuesta no tiene ese archivo o esa tabla
source-formats = una tabla contiene archivos de un solo formato
source-empty = una tabla necesita al menos un archivo
source-missing-delete-column = la tabla `{ $table }` del origen `{ $source_name }` declara `deletes = { "{" } column = { $column } { "}" }`, pero la tabla del origen no tiene la columna `{ $column2 }`
source-deletes-not-runnable = la tabla `{ $table }` del origen `{ $source_name }` declara `{ $option }`, pero { $reason }
source-null-keys = la tabla `{ $table }` del origen `{ $source_name }` tiene { $count } filas con un NULL en su clave { $columns }; la lectura por bloques de clave nunca las lee, así que la carga se detiene. Declara una clave cuyas columnas nunca sean NULL, o quita `key` para que la tabla se cargue entera
source-late-rows = tabla { $source_name }.{ $table }: { $count } filas anteriores a { $since } llegaron tarde; ejecuta mergus backfill --source { $source_name } --table { $table } --from { $oldest }
source-unreachable = no se puede llegar al origen `{ $source_name }`: { $detail }
source-unreadable = no se puede leer el catálogo del origen `{ $source_name }`: { $detail }
source-impact-unknown = no se conocen las filas estimadas ni los índices del origen `{ $source_name }`: { $reason }
source-not-a-directory = la ubicación `{ $location }` de la tabla `{ $table }` del origen `{ $source_name }` no existe o no es una carpeta
source-renumbered = { $file }: { $name } se guarda como { $raw }, porque { $taken } existe
source-rename-case = `rename` lleva `{ $name }` a `{ $target }`, que es igual a la columna raw `{ $existing }` salvo por las mayúsculas; llámala exactamente `{ $existing }`, o ponle otro nombre
source-incremental-without-key = `{ $path }` línea { $line }: la tabla `{ $table }` del origen `{ $source_name }` es incremental pero no declara `key`
source-engine-not-allowed = `{ $path }` línea { $line }: el origen `{ $source_name }` { $problem }
source-no-delete-policy = `{ $path }` línea { $line }: la tabla `{ $table }` del origen `{ $source_name }` es incremental pero no declara `deletes`; no se verán las filas borradas en el origen
source-deletes-refused = `{ $path }` línea { $line }: la tabla `{ $table }` del origen `{ $source_name }` declara `{ $option }`, pero { $problem }
source-pii-unknown-table = `{ $path }` línea { $line }: la clave `{ $key }` de `[pii]` del origen `{ $source_name }` nombra la tabla `{ $table }`, que el origen no declara bajo `[tables]`
source-pii-on-structural-column = `{ $path }` línea { $line }: la clave `{ $key }` de `[pii]` del origen `{ $source_name }` bloquea o seudonimiza la columna `{ $column }`, la { $role } de la tabla `{ $table }`; Mergus necesita los valores reales de esa columna para reanudar una carga, encontrar filas nuevas y detectar borrados
source-pii-not-copied = `{ $path }` línea { $line }: la clave `{ $key }` de `[pii]` del origen `{ $source_name }` bloquea o seudonimiza una columna, pero el origen declara `{ $how }` y no se copia en raw, así que la decisión no se aplicaría; pon `mode = "copy"` y `raw = true`
source-schema-change = la tabla `{ $table }` del origen `{ $source_name }` cambió desde su última carga: { $changes }

source-no-raw-column = la tabla raw no tiene la columna `{ $name }`
source-no-compare-row = DuckDB no devolvió ninguna fila de una comparación
source-raw-rows-lack = las filas de raw no tienen la columna `{ $name }`
source-no-version = DuckDB no devolvió ninguna versión
source-version-not-text = `version()` no devolvió texto
source-fix-formula = una fórmula no tiene un valor guardado: abre el archivo en Excel y guárdalo
source-fix-errors = corrígelas, o pon `errors = "null"` para leerlas como NULL
source-hidden-untold = { $place }: el archivo no dice qué filas están ocultas; se leen todas
source-rows-unordered = las filas de la hoja `{ $sheet }` no están en orden
source-no-visible-sheet = { $file }: ninguna hoja visible corresponde a { $join }
source-sheet-without-table = { $file }: la hoja `{ $sheet }` no contiene ninguna tabla y no se lee
source-holds-other-document = otro tipo de documento
source-holds-opendocument = un archivo OpenDocument
source-holds-zip = un zip de otros archivos
source-holds-web-page = una página web
source-holds-other-data = datos de otro tipo
source-holds-text = texto, como CSV
source-not-read-as-text = una columna no se leyó como texto
source-record-cell = registro { $record }, columna `{ $column }`
source-no-json-layout = ninguna disposición de JSON
source-name-count = DuckDB lee { $described } columnas y el archivo nombra { $named }, así que no se pueden saber los nombres de sus columnas
source-no-dialect = DuckDB no encontró ningún dialecto de CSV
source-no-columns = el archivo no tiene ninguna columna
source-not-a-type = `{ $data_type }` no es un tipo de DuckDB
source-value-unfit = el registro { $record } tiene un valor de la columna `{ $column }` que no cabe en { $target }
source-no-cast = un valor no se convierte
source-field-count = sus registros tienen { $count } campos y `names` da { $count2 }
source-no-delete-column = las filas no tienen la columna de borrados `{ $column }`
source-mark-not-a-value = la marca de avance `{ $watermark }` no es un valor de la columna `{ $column }`
source-compare-without-key = no tiene una `key` que comparar
source-window-not-a-date = su columna incremental falta o no es de fecha u hora
source-no-files = ningún archivo corresponde a { $globs }
source-no-count = el origen no devolvió ninguna cantidad
source-no-null-count = el recuento de claves NULL no devolvió ninguna fila
source-delete-no-key = no hay `key`; `compare` compara las claves del origen con raw
source-delete-no-incremental = no hay `incremental`; la ventana se cuenta sobre una columna incremental de fecha u hora
source-engine-forbidden = declara `engine`, que un origen `{ $kind }` en modo `copy` no puede declarar
source-engine-missing-copy = es un origen `{ $kind }` pero no declara `engine`; un origen `{ $kind }` en modo `copy` admite { $engines }
source-engine-missing = se lee en modo `{ $mode }` pero no declara `engine`; `{ $mode }` admite { $engines }
source-engine-refused = se lee en modo `{ $mode }` con el motor `{ $engine }`, que no admite; `{ $mode }` admite { $engines }
source-chunk-empty = un bloque completo no contiene ninguna fila
source-chunk-no-key = el bloque no tiene la columna clave `{ $name }`
source-key-not-bound = no se puede enlazar un valor de la clave: { $error }
source-describe-no-text = `DESCRIBE` no devolvió la columna de texto `{ $name }`
source-listed = { $items }
source-more-cells = y { $more } más
source-cell = { $place }, { $cell }
source-cell-holding = { $place }, { $cell }: "{ $shown }"
source-above = { $place }: { $count ->
        [one] 1 fila
       *[other] { $count } filas
    } sobre el encabezado
source-outside = { $place }: { $count ->
        [one] 1 celda
       *[other] { $count } celdas
    } fuera de `range`
source-left-out = { $place }: { $count ->
        [one] 1 fila omitida
       *[other] { $count } filas omitidas
    }, sin `{ $required }`: { $left }
source-errors-null = { $place }: { $count ->
        [one] 1 celda con un error leída
       *[other] { $count } celdas con un error leídas
    } como NULL: { $cells }
source-uncomputed-null = { $place }: { $count ->
        [one] 1 celda con una fórmula sin valor leída
       *[other] { $count } celdas con una fórmula sin valor leídas
    } como NULL: { $cells }
source-merged-first = { $place }: { $count ->
        [one] 1 celda de un rango combinado leída
       *[other] { $count } celdas de un rango combinado leídas
    } solo en su primera celda, porque no es texto: { $cells }
source-hidden-rows = { $place }: { $count ->
        [one] 1 fila oculta leída
       *[other] { $count } filas ocultas leídas
    }
source-hidden-columns = { $place }: { $count ->
        [one] 1 columna oculta leída
       *[other] { $count } columnas ocultas leídas
    }
source-or = { $others } o { $last }
source-role-key = clave
source-role-incremental = columna incremental
source-role-delete = columna de borrados
source-column-type = la columna `{ $column }` cambió de tipo, de `{ $old_type }` a `{ $new_type }`
source-column-gone = la columna `{ $column }` (`{ $old_type }`) se quitó o cambió de nombre
source-impact-unknown-value = desconocido
source-impact-rows = hasta { $rows }
source-impact-no-window = ninguna
source-impact = origen { $source_name }.{ $table }: filas estimadas { $rows }, índice { $index }, ventana { $window ->
    [none] ninguna
   *[other] { $window }
  }, carga { $load } ({ $connections } conexiones, { $chunk_rows } filas por bloque, pausa de { $pause } ms)
source-key-without-index = la clave ({ $columns }) de la tabla `{ $table }` del origen `{ $source_name }` no tiene un índice en el origen; índice sugerido: { $suggestion }
source-incremental-without-index = la columna incremental ({ $columns }) de la tabla `{ $table }` del origen `{ $source_name }` no tiene un índice en el origen; índice sugerido: { $suggestion }
source-engine-unidentified = el origen `{ $source_name }` declara el motor `{ $declared }`, pero no se puede identificar el motor que responde: { $detail }
source-common-numbers = números
source-common-dates = fechas
source-common-times = horas
source-common-booleans = booleanos
source-common-text = texto
