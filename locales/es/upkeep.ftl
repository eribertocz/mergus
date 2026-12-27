# The texts of `mergus-upkeep`: why the upkeep of a project stops (MG-REQ-1318).

upkeep-older = `{ $path }` tiene un estado de { $found }, anterior a { $binary } de este binario; ejecuta primero `mergus migrate`
upkeep-newer = `{ $path }` tiene un estado de { $found }, posterior a { $binary } de este binario; usa un binario más nuevo
upkeep-unreadable = no se puede leer el proyecto: { $detail }
upkeep-unwritable = no se puede escribir `{ $path }`: { $message }
upkeep-state-version = versión de estado { $version }
upkeep-ops-version = mergus_ops { $version }
