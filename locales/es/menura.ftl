# The texts of `mergus-menura` (MG-REQ-1318).

menura-missing-member = la comprobación de resumen `{ $check_id }` de `{ $target }` no tiene `{ $member }`; Mergus nunca lo deduce
menura-positions = las posiciones de sus parámetros no son de 1 a { $count }, cada una una vez
menura-period = el parámetro de la posición { $position } está ligado a un período, que solo tiene un resumen
menura-not-scalar = el valor del parámetro de la posición { $position } no es un escalar
menura-missing = Menura no se puede ejecutar desde `{ $program }`, que no es un programa que esté ahí; Mergus necesita Menura { $menura_version } o una versión posterior de la misma versión mayor
menura-version = `{ $program }` es Menura { $found }, y Mergus necesita Menura { $menura_version } o una versión posterior de la misma versión mayor
menura-not-found = el proyecto tiene métricas, y Mergus necesita Menura { $menura_version } para comprobarlas: { $cause }; conecta este equipo una vez, o coloca el archivo `{ $menura_program }` de la versión que está en { $menura_repository }/releases/tag/v{ $menura_version } y define `MERGUS_MENURA` con su ruta; no se escribió nada
menura-differs = `{ $file }` no es el archivo de la versión de Menura { $menura_version }: su SHA-256 es { $found }, no { $expected }; se eliminó, y no se ejecutó nada de él
menura-not-kept = Menura { $menura_version } no se puede guardar en `{ $folder }`: { $reason }
menura-compile = `{ $menura_program } { $command }` falló: { $message }
menura-command = `{ $menura_program } { $command }` falló: { $message }
menura-grain = el grano `{ $grain }` no se agrupa exactamente en `{ $coverage }`
menura-range-period = el período `{ $period }` no es un período `{ $grain }` real

menura-field-missing = a una comprobación de su documento le falta un campo del esquema incluido
menura-not-json = su salida no es JSON: { $error }
menura-no-document = no mostró un documento `{ $contract }` válido
menura-schema-not-json = el esquema incluido no es JSON: { $error }
menura-schema-not-valid = el esquema incluido no compila: { $error }
menura-not-of-schema = su documento no cumple el esquema incluido en `{ $at }`: { $error }
menura-exited = terminó con el estado { $code }
menura-signalled = una señal lo terminó
menura-the-variable = la variable de entorno `MERGUS_MENURA`
menura-the-download = la copia que descargó Mergus
menura-not-used = { $error }; no se usa
menura-program-of = { $program }` de `{ $variable }
menura-no-archive = su versión no tiene un archivo para { $os } en { $arch }
menura-no-cache = no hay una carpeta de caché del usuario a la que descargarlo
menura-none-forbidden = no hay ninguno en este equipo, y `{ $no_download }=1` prohíbe su descarga
menura-none-yet = todavía no hay ninguno en este equipo
menura-none-and = no hay ninguno en este equipo, y { $error }
menura-after-notices = { $notices }; { $cause }
