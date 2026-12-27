# What the messages of every part share (MG-REQ-1318).

# After a name that does not exist: the closest one that does, when there is one.
terms-did-you-mean = { $suggested ->
    [yes] ; ¿quisiste decir `{ $suggestion }`?
   *[no] { "" }
  }
