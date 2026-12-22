# Prints, as JSON, what a confined child needs to know of this interpreter: the program that runs
# without starting another one, the directories of its packages, and what it must read. It loads
# no code of the user: `-S` kept `site` from running.
import json
import os
import site
import sys

# On Windows, the program of a virtual environment only starts that of its base.
program = getattr(sys, "_base_executable", None) or sys.executable
base = os.path.realpath(sys.base_prefix)

if sys.prefix == sys.base_prefix:
    # `-S` leaves the prefix of the base when the program is in a virtual environment.
    above = os.path.dirname(os.path.dirname(os.path.abspath(sys.executable)))
    if os.path.isfile(os.path.join(above, "pyvenv.cfg")):
        sys.prefix = sys.exec_prefix = above

prefixes = [os.path.realpath(sys.prefix)]
packages = [path for path in site.getsitepackages(prefixes) if os.path.isdir(path)]
config = os.path.join(prefixes[0], "pyvenv.cfg")
if os.path.isfile(config):
    with open(config, encoding="utf-8") as file:
        lines = [line.partition("=") for line in file]
    if any(k.strip() == "include-system-site-packages" and v.strip() == "true" for k, _, v in lines):
        packages += [path for path in site.getsitepackages([base]) if os.path.isdir(path)]

if os.name == "nt" or base.endswith((".framework", os.sep + sys.version[:4])):
    # The interpreter, its libraries and its modules are all in one directory of its own.
    read = [base]
else:
    # The base may be shared, such as `/usr` or `~/.local`: only what is Python's is read.
    read = [os.path.realpath(program), os.path.dirname(os.__file__)]
    read += [path for path in sys.path if os.path.isdir(path)]
    library = os.path.join(base, "lib")
    if os.path.isdir(library):
        read += [
            os.path.join(library, name)
            for name in os.listdir(library)
            if name.startswith("libpython")
        ]
print(json.dumps({"program": program, "packages": packages, "read": read + packages}))
