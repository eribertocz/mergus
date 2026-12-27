# What the messages of every part share (MG-REQ-1318).

# After a name that does not exist: the closest one that does, when there is one.
terms-did-you-mean = { $suggested ->
    [yes] ; ¿quisiste decir `{ $suggestion }`?
   *[no] { "" }
  }

## The one word of each term of `spec/glossary.md` (MG-REQ-1318.4)

# `.never` lists the synonyms that no message and no page says in its place (MG-REQ-1786).

-project = proyecto
    .never = repositorio, espacio de trabajo
-source = origen
    .never = fuente, conector, entrada de datos
-adapter = adaptador
    .never = controlador, complemento
-extraction = extracción
    .never = ingesta, sincronización
-raw = raw
    .never = bronce, crudo, datos crudos
-changes-table = tabla de cambios
    .never = tabla delta, registro CDC
-model = modelo
    .never = transformación, trabajo
-step = paso
    .never = fase
-part = parte
    .never = nodo, tarea
-intermediate-table = tabla intermedia
    .never = plata, preparación
-gold-table = tabla gold
    .never = tabla de oro, mart, modelo publicado
-macro = macro
    .never = UDF, función de usuario
-preset-function = función incluida
    .never = función integrada, función predefinida
-parameter = parámetro
    .never = variable
-seed = semilla
    .never = archivo de referencia, datos fijos
-history-table = tabla de historial
    .never = instantánea, tabla SCD
-watermark = marca de avance
    .never = cursor, marcador, marca de agua
-overlap = solape
    .never = solapamiento, superposición
-lookback = ventana de recálculo
    .never = retrospectiva, mirada atrás
-period = período
    .never = partición, fragmento
-token = token
    .never = hash, etag
-fingerprint = huella
    .never = suma de comprobación
-plan = plan
    .never = DAG, grafo
-run = ejecución
    .never = corrida, trabajo, compilación
-gate = barrera
    .never = guardia, compuerta, puerta
-test = prueba
    .never = aserción, expectativa, test
-contract = contrato
    .never = interfaz, API
-manifest = manifiesto
    .never = instantánea, versión publicada
-pointer = puntero
    .never = etiqueta, apuntador
-publication = publicación
    .never = despliegue, lanzamiento
-environment = entorno
    .never = ambiente
-catalog = catálogo
    .never = metadatos, metastore
-journal = diario
    .never = registro de auditoría, bitácora
-ops-tables = tablas ops
    .never = tablas de metadatos, tablas de operación
-incident = incidente
    .never = alerta, incidencia
-secret-reference = referencia de secreto
    .never = credencial, contraseña
-writer-identity = identidad de escritura
    .never = cuenta de servicio
-owner = responsable
    .never = administrador, propietario
