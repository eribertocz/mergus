# The texts of `mergus-project` (MG-REQ-1318).

project-undeclared-environment = el entorno `{ $name }` no está declarado; el declarado más parecido es `{ $closest }`
project-invalid-name = el nombre `{ $name }` de `{ $path }` ({ $kind }) no es un identificador en minúsculas; usa `{ $suggestion }`
project-invalid-toml = `{ $path }` línea { $line } no es TOML 1.0: { $message }
project-unknown-key = `{ $path }` línea { $line }: clave desconocida `{ $key }`{ terms-did-you-mean }
project-invalid-value = `{ $path }` línea { $line }: clave `{ $key }`: { $message }{ terms-did-you-mean }
project-invalid-test = `{ $path }` línea { $line }: { $message }
project-expression = `{ $path }` línea { $line }: la clave `{ $key }` tiene una expresión; los valores de configuración son literales
project-literal-secret = `{ $path }` línea { $line }: la clave `{ $key }` tiene un secreto literal; escribe en su lugar una referencia `{ "{" } secret = "<name>" { "}" }`
project-malformed-reference = `{ $path }` línea { $line }: la clave `{ $key }` no es una referencia de secreto; escribe exactamente `{ "{" } secret = "<name>" { "}" }` o `{ "{" } file = "<path>" { "}" }`
project-invalid-schedule = `{ $path }` línea { $line }: clave `{ $key }`: { $message }
project-non-finite-float = `{ $path }` línea { $line }: la clave `{ $key }` es NaN o infinita
project-unknown-section = `{ $path }` línea { $line }: la sección `{ $section }` no nombra ningún modelo de esta carpeta{ terms-did-you-mean }
project-invalid-ids = `{ $path }` línea { $line }: { $keyed ->
    [yes] la clave `{ $key }`{ " " }
   *[no] { "" }
  }{ $message }
project-duplicate-ids-entry = `{ $path }` línea { $line }: el identificador `{ $identifier }` se da a la vez a `{ $first }` y a `{ $second }`
project-duplicate-identifier = { $first } (`{ $first_path }`) y { $second } (`{ $path }`) tienen el mismo identificador `{ $identifier }`
project-undeclared-seed = la semilla `{ $path }` no está declarada; añade `[seeds.{ $name }]` con los tipos de sus columnas a `code/project.toml`
project-seed-without-file = `{ $path }` línea { $line }: la semilla `{ $name }` está declarada, pero falta `code/seeds/{ $name }.csv`
project-unknown-seed-key = `{ $path }` línea { $line }: clave de semilla desconocida `{ $key }`{ terms-did-you-mean }
project-unknown-seed-type = `{ $path }` línea { $line }: clave `{ $key }`: `{ $type_name }` no es un tipo de columna de DuckDB como lo escribe DESCRIBE, por ejemplo `BIGINT` o `VARCHAR`
project-schema = el esquema de configuración `{ $detail }` no es válido
project-layout-invalid = el proyecto tiene { $count } { $count ->
    [one] problema
   *[other] problemas
  }
project-undeclared = `{ $path }`: ninguna declaración nombra este archivo. Escribe `{ $declaration }` con su tabla, sus entradas y sus columnas, por ejemplo:
    { $lines }
project-async-step = `{ $path }` línea { $line }: el paso `{ $step }` es un `async def`; un paso es un `def` simple, o llámalo `_{ $step }` para que sea una función auxiliar privada
project-sql-step = `{ $path }` línea { $line }: el paso `{ $step }` devuelve SQL, y un modelo `.py` es solo de Polars; escribe esa consulta como un modelo `.sql`, y lee aquí ese modelo
project-foreign-import = `{ $path }` línea { $line } columna { $column }: el módulo `{ $module }` no se puede importar; { $fix }
project-invalid-return = `{ $path }` línea { $line }: el paso `{ $step }` { $problem }
project-unresolved-parameter = `{ $path }` línea { $line } columna { $column }: el parámetro `{ $parameter }` del paso `{ $step }` no es un nombre de `inputs` ni una función de este archivo{ terms-did-you-mean }
project-variadic-parameter = `{ $path }` línea { $line } columna { $column }: el parámetro `{ $parameter }` del paso `{ $step }` admite cualquier número de entradas; nombra cada entrada como un parámetro propio
project-positional-only-parameter = `{ $path }` línea { $line } columna { $column }: el parámetro `{ $parameter }` del paso `{ $step }` es solo por posición; Mergus pasa cada entrada por nombre, así que ponlo después de la `/`
project-step-cycle = `{ $path }` línea { $line }: los pasos { $steps } forman un ciclo
project-missing-result = `{ $path }` no tiene una función `{ $stem }`; define `def { $stem }(...)` para el resultado del modelo
project-python-syntax = `{ $path }`{ $located ->
    [column] { " " }línea { $line } columna { $column }
    [line] { " " }línea { $line }
   *[no] { "" }
  }: no es Python válido: { $message }
project-eager-call = `{ $path }` línea { $line } columna { $column }: `{ $call }` calcula los datos de inmediato; devuelve el LazyFrame
project-large-seed = la semilla `{ $path }` tiene { $bytes } bytes, más de 10.000.000; carga datos de este tamaño desde un origen
project-row-function = `{ $path }` línea { $line } columna { $column }: `.{ $method }()` ejecuta una función de Python fila por fila: es lento, y su memoria no puede pasar al disco; usa expresiones de Polars

project-integer-too-large = entero fuera del rango de 64 bits
project-cron-fields = `{ $text }` no son cinco campos separados por un espacio: minuto, hora, día del mes, mes y día de la semana, como `0 6 * * 1-5`
project-cron-field = el campo { $name ->
    [minute] minuto
    [hour] hora
    [day-of-month] día del mes
    [month] mes
   *[day-of-week] día de la semana
  }, `{ $part }`, { $problem }; escribe `*`, `*/n`, un número de { $low } a { $high }, `a-b` o `a-b/n`, o una lista de ellos separados por comas
project-cron-step-alone = tiene un salto después de `{ $range }`, que no es un rango
project-cron-range = tiene el rango `{ $range }`, cuyo inicio es mayor que su final
project-cron-step = tiene el salto `{ $text }`, que no es un número desde 1
project-cron-number = tiene `{ $text }`, que no es un número de { $low } a { $high }
project-duration-seconds = `{ $value }` no es una duración; escribe un número positivo y una unidad, `second`, `minute`, `hour` o `day`, una o más veces, como `"30 minutes"` o `"1 hour 30 minutes"`
project-duration = `{ $value }` no es una duración; escribe un número positivo y una unidad, `minute`, `hour` o `day`, una o más veces, como `"6 hours"` o `"1 day 12 hours"`
project-window = `{ $value }` no es una ventana; escribe dos horas locales de TOML, como `{"{"} start = 22:00:00, end = 06:00:00 {"}"}`
project-deletes = `{ $value }` no es una forma de encontrar borrados; escribe `{"{"} column = "<name>" {"}"}`, `"compare"` o `"none"`
project-tests = `{ $value }` no es una tabla de pruebas; escribe cada prueba como una clave de `[<model>.checks]` o `[<model>.warnings]`, como `not_null = ["id"]`
project-deletes-files = `{ $value }` no es una forma de encontrar borrados en archivos; escribe `{"{"} column = "<name>" {"}"}` o `"none"`
project-file-not-utf8 = el archivo no es UTF-8
project-fix-secret = ejecuta `mergus secret set { $name }`
project-fix-secret-file = escribe el archivo de secreto `{ $path }`
project-not-a-reference = no es una referencia de secreto; escribe `{"{"} secret = "<name>" {"}"}` o `{"{"} file = "<path>" {"}"}`
project-every = `{ $text }` no es una duración desde 1 minuto, como `5 minutes` o `1 hour`
project-trigger-named-twice = otro disparador se llama `{ $name }`; da a cada disparador su propio nombre
project-time-zone = `{ $zone }` no es un nombre de la base de datos de zonas horarias de la IANA; escribe uno como `UTC` o `America/Lima`
project-trigger-both = un disparador tiene `cron` o `source`, no ambos; divídelo en dos disparadores
project-trigger-neither = el disparador no tiene `cron` ni `source`; añade exactamente uno de ellos
project-every-without-source = `every` es solo para un disparador `source`; quítalo
project-trigger-source-unknown = `{ $name }` no es un origen declarado en `sources/`{ terms-did-you-mean }
project-trigger-rest = es un origen `rest`
project-trigger-mode = se lee en modo `connect` o `live`
project-trigger-load = `load` es `"all"`, o una lista con al menos una conexión o una tabla cargada
project-trigger-load-unknown = `{ $name }` no es una conexión ni una tabla que alguna cargue{ terms-did-you-mean }
project-trigger-raw = tiene `raw = false`
project-trigger-incremental = no tiene ninguna tabla con `incremental`
project-schedule-key-meant = no es una clave de la programación; ¿quisiste decir `{ $name }`?
project-schedule-key = no es una clave de la programación; quítala
project-not-webhook = no es una tabla de `webhook` y `signing_key`
project-not-a-secret-reference = no es una referencia de secreto
project-the-model = el modelo `{ $name }`
project-the-source = el origen `{ $name }`
project-the-table = la tabla `{ $name }` de { $source }
project-the-column = la columna `{ $name }` de { $table }
project-ids-unknown-table = es una tabla desconocida; las tablas son `model` y `source`
project-not-a-table = no es una tabla
project-not-an-identifier = no es un identificador de { $table_name }: un texto `{ $prefix }_` y 16 caracteres base32 en minúscula
project-no-return = no tiene `return`; devuelve un LazyFrame de Polars
project-returns-other = devuelve { $what }; devuelve un LazyFrame de Polars
project-returns-both = devuelve tanto SQL como una expresión de Polars; devuelve un LazyFrame de Polars en cada `return`
project-f-string = una f-string
project-binary-operation = una operación binaria
project-bare-variable = una variable sola
project-format-literal = `.format(...)` de un texto literal
project-import-instead = un módulo de `lib/` se importa por su nombre: escribe `import { $module }`
project-import-only = importa solo `polars`, la biblioteca estándar de Python y los módulos de `lib/`, por su nombre
project-returns-none = `None`
project-trigger-source = el origen `{ $name }` { $why }, así que no puede ser un disparador; usa un disparador `cron` u otro origen
project-ports-tree = el analizador de SQL devolvió un árbol que no es JSON: { $error }
project-run-date = La fecha UTC en que empezó la ejecución
project-run-time = La hora UTC en que empezó la ejecución
project-period-start = Inicio del período que se recalcula, solo en modelos incrementales
project-period-end = Final de ese período, sin incluirlo
project-the-identifier = `{ $identifier }`
project-pauta = `{ $path }`: { $detail } (Pauta { $rule })
project-pauta-line = `{ $path }` línea { $line }: { $detail } (Pauta { $rule })
project-pauta-column = `{ $path }` línea { $line } columna { $column }: { $detail } (Pauta { $rule })
project-pauta-not-utf8 = el archivo no está en UTF-8
project-pauta-anchor = no se aceptan anclas ni alias; escribe el valor otra vez
project-pauta-tag = no se aceptan etiquetas como `!!str`; pon el texto entre comillas
project-pauta-documents = el archivo tiene un segundo documento; una declaración es un archivo
project-pauta-key-not-text = una clave no es un texto; ponla entre comillas
project-pauta-key-repeated = la clave `{ $key }` está escrita dos veces
project-pauta-too-deep = los valores están anidados demasiado hondo
project-pauta-unknown-field = no existe el campo `{ $field }`{ terms-did-you-mean }
project-pauta-missing-field = falta el campo `{ $field }`
project-pauta-missing-field-of = `{ $of }` no tiene `{ $field }`, que necesita
project-pauta-wrong-value = `{ $field }` no puede ser `{ $value }`
project-pauta-not-together = `{ $field }` no puede estar con los otros campos de la declaración
project-pauta-document = la declaración no es válida: { $error }
project-pauta-value = `{ $field }` no es válido: { $error }
project-pauta-decimal = un `decimal(p,s)` no puede tener más decimales que dígitos
project-pauta-file-name = la tabla es `{ $name }`, así que el archivo debe llamarse `{ $expected }`
project-pauta-name-taken = `{ $first }` ya declara la tabla `{ $name }`; dale otro nombre a esta
project-pauta-no-file = no hay un archivo `{ $file }` en el proyecto; su ruta empieza en la carpeta de la declaración
project-pauta-file-not-utf8 = el archivo `{ $file }` no está en UTF-8
project-pauta-schema-case = el esquema `{ $schema }` solo se distingue de `{ $first }` por las mayúsculas; escribe los dos igual
project-pauta-same-name = `{ $field }` tiene `{ $name }` y `{ $first }`, que son un solo nombre; las mayúsculas no distinguen nombres
project-pauta-no-table = la entrada `{ $input }` lee `{ $table }`, que ninguna declaración del proyecto nombra{ terms-did-you-mean }
project-pauta-loop = la tabla depende de sí misma, directamente o por otras tablas
project-pauta-no-column = `{ $field }` nombra `{ $column }`, que no está en `columns`{ terms-did-you-mean }
project-pauta-no-extension = `requires` nombra `{ $extension }`, que no está en `extensions`
project-pauta-personal = `{ $column }` es una columna personal de `{ $table }`: escribe `personal_data: true`, o `personal_data: false` si aquí no lo es
project-pauta-no-part = ninguna entrada se separa en partes; deja al menos una sin `whole: true`
project-pauta-timezone = no existe la zona horaria `{ $zone }`
project-pauta-every = `every` necesita una sola columna en `parts.by`, de tipo `date`, `timestamp` o `timestamptz`
project-pauta-part-count = la entrada `{ $input }` se separa por { $its } columnas, y `parts.by` tiene { $by }
project-pauta-part-column = la entrada `{ $input }` se separa por `{ $column }`, que no está en `{ $table }`; nombra en `part` la columna de esa tabla, o escribe `whole: true`
project-pauta-part-type = la entrada `{ $input }` se separa por `{ $column }`, un `{ $its }`, y la tabla por `{ $by }`, un `{ $own }`: no son las mismas partes
project-pauta-history-columns = `by`, `valid_from` y `valid_to` deben ser columnas distintas
project-pauta-history-type = `{ $column }` de `history` debe ser `timestamptz`
project-pauta-history-required = `{ $column }` no puede ser `required`: está vacía en la versión vigente de una fila
project-pauta-identifies = `{ $column }` es un `{ $kind }`, un tipo que no puede identificar filas ni partes
project-pauta-reference = la comprobación `reference` no encuentra `{ $table }` con esas mismas columnas
project-pauta-reference-type = la comprobación `reference` compara `{ $column }`, un `{ $own }`, con `{ $other }`, un `{ $its }`
project-pauta-check-type = la comprobación `{ $check }` no sirve para el tipo `{ $kind }`
project-pauta-not-of-type = `{ $value }` no es un `{ $kind }`, el tipo de `{ $column }`
project-pauta-example-input = el ejemplo llena `{ $input }`, que no es una entrada
project-pauta-example-column = el ejemplo usa la columna `{ $column }`, que no existe{ terms-did-you-mean }
project-pauta-python-twice = dos archivos de Python tienen el nombre `{ $name }`
project-pauta-script-in-include = `{ $file }` tiene un bloque `script`, que va en el archivo principal
project-pauta-hides-python = `{ $file }` taparía el módulo `{ $name }` de Python; dale otro nombre
project-pauta-script = no se puede leer el bloque `script` de `{ $file }`: { $why }
project-pauta-script-open = no se cierra con una línea `# ///`
project-pauta-script-twice = hay más de uno
project-pauta-script-python = `requires-python` no es una lista de versiones como `">=3.12"`
project-pauta-script-list = `dependencies` no es una lista de textos
project-pauta-script-package = `{ $package }` no es un paquete como `"polars>=1.0"`
project-pauta-not-one-query = el código debe ser una sola consulta
project-pauta-no-query = el archivo no tiene ninguna consulta
project-pauta-changes = `{ $construct }` no es una consulta. Solo Mergus crea y cambia tablas: escribe el `SELECT` que da las filas. Los datos de fuera entran por una conexión de `sources/`
project-pauta-not-sql = DuckDB no puede leer la consulta: { $error }
project-pauta-pivot = Mergus no puede saber qué lee este `PIVOT`: escribe sus valores, por ejemplo `ON month IN (1, 2, 3)`
project-pauta-unknown-construct = Mergus no sabe qué lee `{ $construct }`
project-pauta-undeclared = la consulta lee `{ $name }`, que no está en `inputs`{ terms-did-you-mean }
project-pauta-undeclared-table = la consulta lee `{ $name }`, que no está en `inputs`: agrega ahí { $lines }, y léela con el nombre de la izquierda
project-pauta-check-reads = la consulta de una comprobación lee `{ $name }`: solo lee la tabla de su modelo, como `result`
project-pauta-whole-name = la consulta lee `{ $name }`: escribe `{ $local }`, su nombre en `inputs`
project-pauta-reads-catalog = la consulta lee la lista de tablas de la base, que no está en `inputs`
project-pauta-function = `{ $name }` no es una función que un modelo pueda usar: solo las de DuckDB que no leen nada fuera de `inputs`. Los archivos y las direcciones entran por una conexión de `sources/`
project-pauta-session-value = `{ $name }` es un valor de la sesión, que no está en `inputs`
project-pauta-parameter = la consulta tiene el parámetro `${ $name }`, y no hay parámetros: escribe el valor, o léelo de un modelo de una fila
project-pauta-column-twice = el código da dos veces la columna `{ $column }`; las mayúsculas no distinguen nombres
project-pauta-column-extra = el código da la columna `{ $column }`, que no está en `columns`{ terms-did-you-mean }
project-pauta-column-missing = el código no da la columna `{ $column }`, que está en `columns`
project-pauta-column-type = el código da `{ $column }` como `{ $given }`, y `columns` dice `{ $declared }`: escribe `CAST({ $name } AS { $duckdb })`
project-former-key = `{ $path }` línea { $line }: `{ $key }` ya no es una opción: { $instead }
project-former-field = lo dice la declaración del modelo, en `{ $field }`
project-former-none = nada lo dice, porque la declaración del modelo no lo necesita; quítala
project-former-parameters = no hay parámetros; escribe el valor en el modelo, o en un modelo de una fila que los demás lean
project-former = `{ $path }`: Mergus no lee este archivo: { $accepted }
project-former-macros = un modelo usa solo las funciones de DuckDB; lo que varios modelos comparten es un modelo que leen
project-wrong-schema = `{ $path }` línea { $line }: `{ $name }` no puede ser un modelo, porque Mergus o DuckDB se reserva el esquema `{ $schema }`; usa `intermediate`, `gold` u otro
project-external-schema = `{ $path }` línea { $line }: `{ $name }` es externa, y una tabla externa es la que carga una conexión: `raw.<tabla>`
project-repeated-table = `{ $path }` línea { $line }: las conexiones `{ $first }` (`{ $first_path }`) y `{ $second }` cargan una tabla llamada `{ $name }`; escribe `name = "{ $proposed }"` en `[tables.{ $table }]`
project-pauta-not-loaded = ninguna conexión carga `{ $table }`{ terms-did-you-mean }
project-pauta-refused = DuckDB no puede preparar la consulta: { $error }
project-pauta-extension = Mergus no conoce la extensión `{ $extension }` de `requires`
project-pauta-no-engine = `code` no tiene un archivo para un motor que Mergus use: escribe `duckdb` o `python`
project-pauta-not-yet = esta versión de Mergus lee `{ $field }` y no lo ejecuta
project-pauta-external-missing = la tabla `{ $table }` no tiene la columna `{ $column }`{ terms-did-you-mean }
project-pauta-external-twice = la tabla `{ $table }` tiene dos columnas `{ $column }`; las mayúsculas no distinguen un nombre de otro
project-pauta-external-type = la tabla `{ $table }` tiene `{ $column }` como `{ $given }`, cuyos valores no caben en `{ $declared }`
project-unpublished = `{ $path }` línea { $line }: ningún reporte ve `{ $name }`, porque solo se publica el esquema `gold`
project-gold-not-stored = `{ $path }` línea { $line }: el reporte de `{ $name }` cambia en cuanto cambia raw, sin una publicación, porque tiene `stored: false`
project-reads-gold = `{ $path }` línea { $line }: `{ $name }` lee `{ $table }`, y las tablas van de raw a gold
project-gold-python-not-stored = `{ $name }` está en Python y tiene `stored: false`: ningún reporte podría leerla, porque solo Mergus la calcula
project-gold-not-in-store = `{ $name }` tiene `stored: false` y lee algo que el almacén no tiene: ningún reporte podría leerla, porque solo Mergus la calcula
project-lineage-none = `{ $path }` línea { $line }: `{ $name }` no usa ninguna tabla de raw: su linaje no está garantizado
project-lineage-python = `{ $path }` línea { $line }: `{ $name }` pasa por Python: Mergus conoce las tablas que recibió, y no qué más leyó
project-lineage-made = `{ $path }` línea { $line }: `{ $name }` tiene filas que no vienen de ninguna tabla: Mergus conoce las tablas que lee, y no de dónde vienen estas
project-breaks = el cambio rompe a quien lee `{ $name }`: { $changes }
project-breaks-readers = el cambio rompe a quien lee `{ $name }`: { $changes }. Lo que cambia lo leen { $readers }
project-breaks-removed = pierde la columna `{ $column }`
project-breaks-type = `{ $column }` era `{ $was }` y es `{ $now }`
project-breaks-required = `{ $column }` ya no es `required`
project-breaks-key = su `key` era { $was } y es { $now }
project-breaks-no-key = ninguna
project-breaks-not-own = el almacén tiene una tabla o una vista `{ $name }` que Mergus no hizo, y la corrida la reemplazaría
project-pauta-external-none = todavía no se cargó nada en `{ $table }`
project-pauta-no-declaration = la entrada `{ $input }` lee `{ $table }`, que no tiene declaración{ terms-did-you-mean }: la escribe la primera carga de una tabla que un modelo lee, `mergus load`, y `mergus declare { $table }` escribe la de una ya cargada
