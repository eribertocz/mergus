---
id: extract-python
title: A connection written in Python
crate: mergus-load
phase: "0.10"
status: draft
depends_on: [extract-sources, storage-raw]
---

# A connection written in Python

Data from outside enters only by a connection, and always lands in raw. When no other kind serves, a connection is written in Python: an API, a
web page, a file in a strange format.

```python
# code/sources/weather.py  →  raw.weather.daily and raw.weather.cities
import os, httpx

def daily():
    for page in range(1, 13):
        answer = httpx.get("https://api.example.com/daily", params={"page": page, "key": os.environ["WEATHER_KEY"]})
        yield answer.json()["days"]          # a list of records: one part

def cities():
    import polars as pl
    return pl.read_excel("/home/ana/cities.xlsx")
```

```toml
# code/sources/weather.toml, only when something is to be said
kind = "python"
secrets = ["weather_key"]

[tables.daily]
key = "day"
```

### MG-REQ-0466 · Data enters by a connection and lands in raw

Data from outside the project MUST enter only by a connection of `sources/`, and every row of it MUST land in raw:

1. MG-REQ-0466.1: a connection is PostgreSQL or another database of MG-REQ-0196, files (CSV, Excel, Parquet, JSON), an API or Python.
2. MG-REQ-0466.2: the modes `connect` and `live` and the option `raw = false` are no more: the key `mode` and the key `raw` are unknown keys. A
   table that another tool keeps in a lake is loaded as any other.
3. MG-REQ-0466.3: no other way in exists: a model reads no data from outside (MG-REQ-0606, MG-REQ-0628), and no folder of the project is loaded
   by itself.

- Kind: behavior
- Verify: test `mg_req_0466_data_enters_by_a_connection_into_raw`
- Depends: MG-REQ-0401
- Decision: 0200

### MG-REQ-0467 · The Python of a connection is free, and delivers tables

`sources/<connection>.py` MUST be plain Python, run by the Python of the person (MG-REQ-0627), whose functions deliver the tables of the connection:

1. MG-REQ-0467.1: each function defined at the top level of the file whose name does not start with `_` is a table, `raw.<connection>.<function>`, and is called
   with no argument. A function that is imported is none. A file with no such function, or one with a required parameter, is a validation error with
   the next free `MG-04xx` code and exit code 1. Mergus reads the file without running it to know its tables.
2. MG-REQ-0467.2: it delivers one of these: an object that exports Arrow (`__arrow_c_stream__` or `__arrow_c_array__`), such as a table of PyArrow, Polars, pandas or a relation of
   DuckDB; a lazy table of Polars, which Mergus collects; or a list of records, which are dictionaries.
3. MG-REQ-0467.3: it delivers it whole, with `return`, or by parts, with `yield`. Each part is written as it arrives, so that memory does not grow with the table.
4. MG-REQ-0467.4: all the parts of a table enter raw, or none: readers see them when the function ended well (MG-REQ-0542). A part whose columns or
   types do not fit those of the parts before fails the load, and names the part, the column and both types.
5. MG-REQ-0467.5: a list of records takes the union of their names as its columns, in the order in which they appear, and one type for each that holds all its values without
   loss; a name that a record lacks is NULL. A nested value keeps its form as a list or a struct. An empty list delivers no row and changes no column.
6. MG-REQ-0467.6: anything else is an error with the next free `MG-04xx` code that names the type delivered and the three accepted.
7. MG-REQ-0467.7: `sources/<connection>.toml` beside it is optional. With `kind = "python"` it takes `secrets` and, for each table, the options of `extract/loads.md`:
   `key`, `incremental` and `deletes`. A table it names that the file does not define is an error of MG-REQ-0331's kind.
8. MG-REQ-0467.8: with `incremental` the function may read where the last load stopped in `os.environ["MERGUS_SINCE"]`, a text that is absent the first
   time. Rows it delivers again are the same rows (MG-REQ-0412).
9. MG-REQ-0467.9: columns that look personal wait for a decision as in any connection (MG-REQ-0406). What it prints goes to the log of the run, with
   secrets taken out.

- Kind: behavior
- Verify: test `mg_req_0467_python_connection_delivers_tables`
- Depends: MG-REQ-0466, MG-REQ-0542, MG-REQ-0627
- Decision: 0200

### MG-REQ-0468 · The Python of a connection never reaches the stores

It MAY use the internet, start programs and read and write any file that the person can, and MUST NOT reach the stores:

1. MG-REQ-0468.1: it is given no address, no key and no connection of a store, and the only secrets it gets are those its `secrets` names, each as an
   environment variable with the name in capitals. No other program gets one (MG-REQ-1067).
2. MG-REQ-0468.2: the operating system denies it the warehouse, the data where it is, operations, the work folder and the keychain, by the mechanism of each platform. The
   credentials of the store, in the environment or in the files of a cloud SDK that Mergus uses for it, are taken from its environment and denied. Where a platform cannot deny a
   folder and allow the rest, Mergus says so in `doctor`, compares each catalog before and after, and fails the load, publishing nothing, when one changed. That notices a
   write and not a read, and `doctor` says so.
3. MG-REQ-0468.3: a project that was not made on this computer and has connections in Python is allowed once there. The screen asks when the project is opened, and a
   terminal at the first command that loads or computes: it says that the project has connections with code that uses the internet and can read the files of the person,
   names those files, and asks "Do you allow it?", with "Yes" and "No". "Yes" runs nothing by itself. It holds for the project on that computer, for what is added or
   changed later too.
4. MG-REQ-0468.4: until it is allowed the project is only looked at: its models, its connections and all its code are shown, and no command loads or computes, not
   even a model in SQL. On the screen those buttons are off, and a line says that the permission is missing, with the button "Allow". What is scheduled does not run,
   is recorded as not run for that reason, and is not made up for later.
5. MG-REQ-0468.5: without a terminal, `--allow-python` or `MERGUS_ALLOW_PYTHON=<project>` allows it, and otherwise a command that loads or computes stops with the next
   free `MG-10xx` code and exit code 1. The answer is kept on the computer, never in the project.
6. MG-REQ-0468.6: its time and its memory have the limits of the run, and it ends with the run, with every program it started.

- Kind: behavior
- Verify: test `mg_req_0468_python_connection_never_reaches_a_store`
- Depends: MG-REQ-0467, MG-REQ-1001, MG-REQ-1067
- Decision: 0200
