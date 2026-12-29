# The texts of `mergus-adapter` (MG-REQ-1318).

adapter-arrow = arrow stream failed: { $error }
adapter-storage = storage failed: { $cause }
adapter-version-unavailable = table `{ $table }` has no readable version `{ $version }`
adapter-cannot-discard = the adapter does not forget what it wrote and did not commit

adapter-not-declared = the storage adapter does not declare { $missing }
adapter-write-mode = write mode `{ $mode }`
adapter-versioning = data versioning
adapter-transactions = multi-table transactions
adapter-clients = concurrent clients
adapter-exact-type = exact storage of type `{ $data_type }`
