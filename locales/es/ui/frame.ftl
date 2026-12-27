# The texts of the frame of the UI, of its search and of what every screen shares (MG-REQ-1318).

## The frame

frame-title = { $piece } · { $project } · Mergus
frame-sections = Secciones
frame-more = Más
frame-opening = Abriendo tu proyecto…
frame-open = { $count ->
    [one] 1 abierto
   *[other] { $count } abiertos
  }
frame-look = Aspecto
frame-unreached = Mergus no responde
frame-unreached-more = Mira si mergus ui sigue en marcha en su terminal. Esta página lo intenta de nuevo sola.
frame-signed-out = Esta página necesita otra dirección
frame-signed-out-more = Pulsa Enter en la terminal donde corre mergus ui y abre la dirección que escribe.
frame-none = Todavía no funciona ninguna sección
frame-none-more = Esta versión de Mergus no tiene ninguna. Usa los comandos de la terminal, como mergus status.
frame-missing = Esta dirección no muestra nada
frame-missing-more = El enlace no está completo, o lo que mostraba no está en este proyecto.
frame-first = Ir a { $section }
frame-unsaved = Lo que no guardaste aquí se pierde.
frame-lose = Salir sin guardar
frame-cancel = Cancelar
frame-stay = Quedarme
frame-from = Esta pregunta es de { $piece }, una parte de { $module }.
piece-failed = Esta parte no se abrió
piece-failed-more = El resto de la página funciona. Ábrela de nuevo y, si vuelve a fallar, actualiza Mergus.

## The search

search = Buscar
search-hint = Una tabla, una columna, una ejecución, una acción…
search-none = Nada tiene ese nombre
search-none-more = Escribe otra parte del nombre.
search-failed = El proyecto no respondió. Aquí están solo las secciones y las acciones.
search-found = { $count ->
    [one] 1 resultado
   *[other] { $count } resultados
  }
kind-source = Origen
kind-raw = Tabla cruda
kind-model = Modelo
kind-gold = Tabla gold
kind-column = Columna
kind-run = Ejecución
kind-incident = Incidente
kind-environment = Entorno
kind-section = Sección
kind-action = Acción

## What a person may do: the titles and descriptions of the manifest

permission-view = Ver
permission-view-more = Ver todo lo que muestra el proyecto. No cambia nada.
permission-operate = Ejecutar
permission-operate-more = Ejecutar y cargar de nuevo, parar, reintentar y publicar un archivo.
permission-change = Cambiar
permission-change-more = Editar modelos, guardar un secreto y decidir qué es un dato personal.
permission-promote = Promover
permission-promote-more = Promover un entorno y volver atrás.

## What every screen shares

retry = Intentar de nuevo
unknown = No se sabe: { $reason }
part-stale = Sin conexión desde las { $time }
time-utc = Mostrar en UTC
time-project = Mostrar en la hora del proyecto
scope-published = Publicado el { $time }, { $ago }
scope-unpublished = Nunca publicado
scope-past = Como estaba el { $time }. Volver a ahora
copy-by-hand = El navegador no lo copió. El texto está seleccionado: pulsa Ctrl+C, o Cmd+C en un Mac.
error-unknown = Algo falló dentro de Mergus
error-unknown-more = Inténtalo de nuevo. Si vuelve a fallar, lee lo que dice la terminal de mergus ui.
error-unreached = Mergus no responde
error-unreached-more = Mira si mergus ui sigue en marcha en su terminal e inténtalo de nuevo.
file-place = Pon el archivo en { $folder }, o ejecuta esto en la terminal:

## The states and the components that the catalog shows with those of `components.ftl`

catalog-times = Fechas y horas
catalog-scopes = Lo que mira la pantalla
catalog-stale = Sin conexión
catalog-past = Otro momento

## The example sections of the tests

sample-incidents = Incidentes
sample-connections = Conexiones
sample-models = Modelos
sample-settings = Ajustes
sample-runs-more = Tus ejecuciones aparecen aquí.
sample-run-now = Ejecutar ahora
sample-run-question = ¿Ejecutar todas las tablas ahora?
