# The texts of `mergus-project` (MG-REQ-1318).

project-undeclared-environment = el entorno `{ $name }` no está declarado; el declarado más parecido es `{ $closest }`
project-unknown = `--param`: `[parameters]` de `code/project.toml` no declara `{ $name }`{ terms-did-you-mean }
project-invalid = `--param`: el valor de `{ $name }`, un `{ $declared }`, { $reason }
project-other-type = `--param`: `{ $name }` es un `{ $declared }`, pero el valor es un `{ $given }`
project-step-edit-error = `{ $path }`: { $reason }; no se escribió nada
project-python = los pasos de un modelo `.py` se editan en su texto; guárdalo con `save_python_model`
project-sql = un modelo `.sql` se edita paso a paso, no se guarda como un texto
project-no-model = el proyecto no tiene un modelo `{ $detail }`
project-no-step = el modelo no tiene un paso `{ $detail }`
project-after-itself = el paso `{ $detail }` no se puede poner después de sí mismo
project-empty-name = el nombre de un paso no puede estar vacío
project-last-step = el último paso siempre es `{ $detail }`; cambia el nombre del modelo para cambiar el de su resultado
project-columns-last = el paso `{ $detail }` tiene una lista de columnas, así que no puede ser el último paso
project-hidden = el paso `{ $step }` leería otra tabla: una tabla o un alias dentro de él oculta `{ $name }`; pon otro nombre a uno de los dos
project-unreadable = no se pueden leer los pasos del archivo: { $detail }
project-duplicate-model = el modelo `{ $name }` está definido dos veces: `{ $first }` y `{ $second }`
project-two-languages = el modelo `{ $name }` tiene dos archivos, `{ $first }` y `{ $second }`; conserva uno de ellos
project-invalid-name = el nombre `{ $name }` de `{ $path }` ({ $kind }) no es un identificador en minúsculas; usa `{ $suggestion }`
project-invalid-toml = `{ $path }` línea { $line } no es TOML 1.0: { $message }
project-unknown-key = `{ $path }` línea { $line }: clave desconocida `{ $key }`{ terms-did-you-mean }
project-invalid-value = `{ $path }` línea { $line }: clave `{ $key }`: { $message }{ terms-did-you-mean }
project-invalid-test = `{ $path }` línea { $line }: { $message }
project-invalid-partition = `{ $path }` línea { $line }: la clave `{ $key }` no es un período; escribe `date_trunc('<grain>', <column>)`, con el grano `day`, `week`, `month`, `quarter` o `year`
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
project-unknown-reference = `{ $path }` línea { $line } columna { $column }: `{ $name }` no es un modelo, una tabla de un origen ni una semilla del proyecto{ terms-did-you-mean }
project-forbidden-sql = `{ $path }` línea { $line } columna { $column }: { $construct }: no se permite; un modelo es exactamente un SELECT de solo lectura
project-model-cycle = los modelos { $models } forman un ciclo: { $references }
project-unpreparable-sql = `{ $path }`: DuckDB no puede preparar el modelo: { $message }
project-positional-parameter = `{ $path }` línea { $line } columna { $column }: el parámetro `{ $written }` va por posición; los parámetros de ejecución van por nombre: `$run_date`, `$period_start` o `$period_end`
project-forbidden-macro-file = `{ $path }`: { $reason }; un archivo de macros solo contiene instrucciones CREATE MACRO
project-duplicate-macro = la macro `{ $name }` está definida dos veces: `{ $first }` y `{ $path }`
project-macro-shadows-builtin = `{ $path }`: la macro `{ $name }` oculta la función propia de DuckDB `{ $builtin }`
project-undeclared-seed = la semilla `{ $path }` no está declarada; añade `[seeds.{ $name }]` con los tipos de sus columnas a `code/project.toml`
project-seed-without-file = `{ $path }` línea { $line }: la semilla `{ $name }` está declarada, pero falta `code/seeds/{ $name }.csv`
project-unknown-seed-key = `{ $path }` línea { $line }: clave de semilla desconocida `{ $key }`{ terms-did-you-mean }
project-unknown-seed-type = `{ $path }` línea { $line }: clave `{ $key }`: `{ $type_name }` no es un tipo de columna de DuckDB como lo escribe DESCRIBE, por ejemplo `BIGINT` o `VARCHAR`
project-schema = el esquema de configuración `{ $detail }` no es válido
project-layout-invalid = el proyecto tiene { $count } { $count ->
    [one] problema
   *[other] problemas
  }
project-parameter-invalid = `{ $path }` línea { $line }: la clave `{ $key }` { $reason }
project-undeclared = `{ $path }` línea { $line }: clave `{ $key }`: el entorno `{ $environment }` da a `{ $name }` el tipo `{ $given }`, pero `[parameters]` no declara `{ $name }`, así que allí no tiene tipo{ terms-did-you-mean }
project-parameter-other-type = `{ $path }` línea { $line }: clave `{ $key }`: el entorno `{ $environment }` da un `{ $given }`, pero `[parameters]` declara `{ $name }` como `{ $declared }`
project-name-taken = `{ $path }`{ $located ->
    [yes] { " " }línea { $line }
   *[no] { "" }
  }: { $object ->
    [model] el modelo
    [raw-table] la tabla raw
    [step] el paso
    [macro] la macro
   *[seed] la semilla
  } `{ $name }` se llama como el { $like ->
    [run] parámetro de ejecución
   *[project] parámetro de `code/project.toml`
  } `{ $name }`; cambia el nombre de uno de los dos
project-parameter-unknown = `{ $path }` línea { $line } columna { $column }: el paso `{ $step }` nombra el parámetro `{ $name }`, que { $period ->
    [yes] solo tiene un modelo incremental con `partition_by`
   *[no] no da ni una ejecución ni `code/project.toml`
  }{ terms-did-you-mean }; puede usar { $usable }
project-annotation = `{ $path }` línea { $line } columna { $column }: el argumento `{ $argument }` del paso `{ $step }` está anotado `{ $annotation }`, pero recibe un `{ $received }`
project-async-step = `{ $path }` línea { $line }: el paso `{ $step }` es un `async def`; un paso es un `def` simple, o llámalo `_{ $step }` para que sea una función auxiliar privada
project-sql-step = `{ $path }` línea { $line }: el paso `{ $step }` devuelve SQL, y un modelo `.py` es solo de Polars; escribe esa consulta como un modelo `.sql`, y lee aquí ese modelo
project-foreign-import = `{ $path }` línea { $line } columna { $column }: el módulo `{ $module }` no se puede importar; { $fix }
project-invalid-return = `{ $path }` línea { $line }: el paso `{ $step }` { $problem }
project-unresolved-parameter = `{ $path }` línea { $line } columna { $column }: el parámetro `{ $parameter }` del paso `{ $step }` no es un parámetro, un paso de este archivo, un modelo, una tabla raw ni una semilla{ terms-did-you-mean }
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
project-recursive = `{ $path }` línea { $line }: los pasos de un modelo no pueden ser `WITH RECURSIVE`; escribe la expresión recursiva dentro de un paso
project-none = `{ $path }` no tiene ningún paso; un modelo necesita al menos uno
project-position = `{ $path }` línea { $line }: el paso { $position } se llama `{ $name }`, el nombre de otra posición; llámalo `{ $expected }`
project-name = `{ $path }` línea { $line }: el nombre de paso `{ $name }` { $reason }; llámalo `{ $expected }`
project-repeated = `{ $path }` línea { $line }: el nombre de paso `{ $name }` se usa dos veces en el modelo; llámalo `{ $expected }`
project-skips-previous = `{ $path }` línea { $line }: el paso `{ $step }` no lee `{ $expected }`, el paso anterior
project-not-before = `{ $path }` línea { $line }: el paso `{ $step }` lee `{ $name }`, que es { $itself ->
    [yes] el propio paso
   *[no] un paso posterior
  }; lee { $first ->
    [yes] un modelo, una tabla raw o una semilla
   *[no] `{ $expected }`, el paso anterior
  }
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
project-not-toml-value = no es un valor de TOML; un texto lleva comillas, como en `country='"PE"'`
project-not-parameters = no es una tabla de parámetros; escribe `<name> = <value>` en ella
project-run-parameter-name = es el nombre de un parámetro de ejecución; elige otro nombre
project-not-identifier = no es un identificador en minúsculas; usa `{ $valid }`
project-secret-parameter = es un secreto; un parámetro es un ajuste que todos leen, nunca un secreto
project-array-types = es una lista de un `{ $first }` y un `{ $other }`; sus valores tienen un solo tipo
project-array-empty = es una lista vacía, que no da ningún tipo a sus valores
project-integer-out-of-range = es un entero fuera del rango de 64 bits
project-nan = es NaN o infinito
project-array-nested = contiene una lista dentro de otra; un parámetro es como mucho una lista
project-parameter-table = es una tabla; un parámetro es un valor, o una lista de valores de un solo tipo
project-local-time = es una hora local, que no es un tipo de parámetro; escríbela con una fecha
project-date-out-of-range = es una fecha fuera de rango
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
project-macro-not-utf8 = su texto no es UTF-8
project-macro-refused = DuckDB rechaza una instrucción ({ $message })
project-macro-other-objects = crea objetos que no son macros, vistos en { $functions }
project-in-the-macro = { $construct } en la macro `{ $name }`
project-step-reserved = empieza por `_step`, que está reservado para Mergus
project-step-pattern = no cumple `^[a-z][a-z0-9_]*$`
project-step-taken = es el nombre de un modelo, una tabla raw o una semilla del proyecto
project-starts-recursive = empieza por `WITH RECURSIVE`
project-has-no-step = no tiene ningún paso
project-no-list-of-queries = no es una lista de consultas
project-text-not-utf8 = un texto que no es UTF-8
project-table-named = el nombre de tabla `{ $table }`
project-no-statement = ninguna instrucción
project-statements = { $count } instrucciones
project-no-tree = ningún árbol
project-not-a-select = una instrucción que DuckDB no analiza como un SELECT ({ $message })
project-unreadable-steps = unos pasos que no se pueden leer
project-table-function = la función de tabla `{ $name }`
project-function = la función `{ $name }`
project-import-instead = un módulo de `lib/` se importa por su nombre: escribe `import { $module }`
project-import-only = importa solo `polars`, la biblioteca estándar de Python y los módulos de `lib/`, por su nombre
project-reads = `{ $path }` línea { $line } lee `{ $name }`
project-returns-none = `None`
project-trigger-source = el origen `{ $name }` { $why }, así que no puede ser un disparador; usa un disparador `cron` u otro origen
project-ports-tree = el analizador de SQL devolvió un árbol que no es JSON: { $error }
project-ports-not-read = el analizador de SQL no lee `{ $text }`
project-ports-steps = los pasos escritos para `{ $path }` no se leen de vuelta como se dieron
project-run-date = La fecha UTC en que empezó la ejecución
project-run-time = La hora UTC en que empezó la ejecución
project-period-start = Inicio del período que se recalcula, solo en modelos incrementales
project-period-end = Final de ese período, sin incluirlo
project-the-identifier = `{ $identifier }`
