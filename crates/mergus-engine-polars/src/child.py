# The Python child of a Polars model (MG-REQ-0679). It is confined before this program starts
# (MG-REQ-0688): it reaches Mergus only through its standard input and output.
#
# Both directions carry frames: one byte that names the frame, eight that give the length of its
# body (little endian), and the body. Mergus first sends the job, `J`, a JSON document:
#
#   {"mode": "plan" or "execute", "file": the model file as errors name it,
#    "lib": the project's `lib` as errors name it, "inputs": [the name of each input],
#    "steps": [{"name": ..., "inputs": [{"parameter": ..., "step": ..., "input": ... or
#    "value": ...}]}]}
#
# A "value" is that of a parameter of the project or of the run: JSON, with a date as
# {"date": days} and a date-time as {"timestamp": microseconds} or, in UTC,
# {"timestamptz": microseconds}, all from 1970-01-01.
#
# then one `I` per input, in that order: the Arrow stream of its schema. The child sends:
#
#   N  asks for the next rows of a reading of an input: {"reading", "input", "columns"}; Mergus
#      answers `B`, an Arrow stream, or `E`, at the end
#   C  ends a reading before its last row: {"reading"}
#   R  a part of the result, an Arrow stream; the first has its schema and no rows
#   S  the report, last: {"status": "ok", "columns": {input: [name, ...]}}, or how it failed
#
# The working directory holds the copy of the model file, `model.py`, and that of `lib`.
import datetime
import io
import json
import os
import site
import struct
import sys
import threading

HERE = os.getcwd()
MODEL = os.path.join(HERE, "model.py")
LIB = os.path.join(HERE, "lib")

# The key the model is registered under in `sys.modules`: no import can name it, so the model
# never shadows a module of the standard library, of `lib` or of the interpreter.
MODEL_KEY = "__mergus_model__"

# How many rows of the result one frame has, at most.
ROWS = 65536

HEADER = struct.Struct("<cQ")


class Pipes:
    """The two pipes, kept from the user's code: what it prints goes to standard error."""

    def __init__(self):
        sys.stdout.flush()
        self.input = os.fdopen(os.dup(0), "rb")
        self.output = os.fdopen(os.dup(1), "wb")
        os.dup2(2, 1)
        nothing, other = os.pipe()
        os.close(other)
        os.dup2(nothing, 0)
        os.close(nothing)
        # Polars reads several inputs from several threads: a question and its answer go
        # together.
        self.lock = threading.Lock()

    def read(self):
        header = self.input.read(HEADER.size)
        if len(header) < HEADER.size:
            raise EOFError("Mergus closed the pipe")
        kind, length = HEADER.unpack(header)
        body = self.input.read(length)
        if len(body) < length:
            raise EOFError("Mergus closed the pipe")
        return kind, body

    def write(self, kind, body):
        self.output.write(HEADER.pack(kind, len(body)))
        self.output.write(body)
        self.output.flush()

    def tell(self, kind, body):
        with self.lock:
            self.write(kind, body)

    def ask(self, question):
        with self.lock:
            self.write(b"N", json.dumps(question).encode())
            return self.read()


class Input:
    """An input as a LazyFrame that reads it from the pipe, each time the plan reads it."""

    readings = 0

    def __init__(self, pl, pipes, name, schema, empty):
        self.pl = pl
        self.pipes = pipes
        self.name = name
        self.schema = schema
        self.empty = empty
        # The columns asked for so far: what a step reads itself, with `collect`.
        self.asked = set()

    def read(self, columns, predicate, rows, _size):
        names = list(self.schema) if columns is None else list(columns)
        # Rows of no column would lose their number on the way: the first one carries it.
        counting = not names
        if counting:
            names = list(self.schema)[:1]
        self.asked.update(names)
        if self.empty:
            return
        with self.pipes.lock:
            Input.readings += 1
            question = {"reading": Input.readings, "input": self.name, "columns": names}
        ended = False
        try:
            while rows is None or rows > 0:
                kind, body = self.pipes.ask(question)
                if kind == b"E":
                    ended = True
                    return
                frame = self.pl.read_ipc_stream(io.BytesIO(body), use_pyarrow=False)
                if rows is not None:
                    frame = frame.head(rows)
                    rows -= frame.height
                if predicate is not None:
                    frame = frame.filter(predicate)
                if counting:
                    bare = frame.select([])
                    frame = bare if bare.height == frame.height else frame
                yield frame
        finally:
            if not ended:
                self.pipes.tell(b"C", json.dumps({"reading": question["reading"]}).encode())

    def frame(self):
        from polars.io.plugins import register_io_source

        return register_io_source(self.read, schema=self.schema)

    def planned(self, plan):
        """The columns the optimized `plan` reads of this input, in its order."""
        found = set(self.asked)
        for source, columns in plan:
            if source == self.read:
                found.update(self.schema if columns is None else columns)
        return [name for name in self.schema if name in found]


def sources(frame):
    """The function and the columns of every Python source of the optimized plan of `frame`."""
    found = []

    def visit(plan, node):
        plan.set_node(node)
        try:
            seen = plan.view_current_node()
        except NotImplementedError:
            # A node Polars does not show, such as a function of the user; what it reads is
            # below it.
            seen = None
        if type(seen).__name__ == "PythonScan":
            found.append((getattr(seen.options[0], "io_source", None), seen.options[1]))
        plan.set_node(node)
        for below in plan.get_inputs():
            visit(plan, below)

    plan = frame._ldf.visit()
    visit(plan, plan.get_node())
    return found


class Failure(Exception):
    """An exception of the user's code, and where it came from."""

    def __init__(self, status, step, error):
        self.report = {
            "status": status,
            "step": step,
            "type": type(error).__name__,
            "message": str(error),
        }


class Names:
    """The project's names of the files copied here."""

    def __init__(self, job):
        # The separator keeps a longer name that starts the same.
        self.copies = [(MODEL, job["file"]), (LIB + os.sep, job["lib"] + os.sep)]

    def original(self, text):
        for copy, original in self.copies:
            text = text.replace(copy, original)
        return text


def importer(names):
    """Makes the modules of `lib` name the project's files in their code and errors."""
    import importlib.machinery as machinery

    class Loader(machinery.SourceFileLoader):
        def source_to_code(self, data, path, *args, **kwargs):
            return super().source_to_code(data, names.original(path), *args, **kwargs)

    details = [
        (machinery.ExtensionFileLoader, machinery.EXTENSION_SUFFIXES),
        (Loader, machinery.SOURCE_SUFFIXES),
        (machinery.SourcelessFileLoader, machinery.BYTECODE_SUFFIXES),
    ]
    hook = machinery.FileFinder.path_hook(*details)

    def of_lib(path):
        if path != LIB and not path.startswith(LIB + os.sep):
            raise ImportError(path)
        return hook(path)

    sys.path_hooks.insert(0, of_lib)
    sys.path.insert(0, LIB)
    return Loader


def load(job, names):
    """The functions of the steps, by name."""
    loader = importer(names)
    import importlib.util

    try:
        spec = importlib.util.spec_from_file_location(
            MODEL_KEY, MODEL, loader=loader(MODEL_KEY, MODEL)
        )
        module = importlib.util.module_from_spec(spec)
        module.__file__ = job["file"]
        sys.modules[MODEL_KEY] = module
        spec.loader.exec_module(module)
        return {step["name"]: getattr(module, step["name"]) for step in job["steps"]}
    except BaseException as error:
        raise Failure("load_failed", job["steps"][-1]["name"], error) from None


def argument(value):
    """The value of a parameter, of its Python type (MG-REQ-0695)."""
    if isinstance(value, list):
        return [argument(item) for item in value]
    if not isinstance(value, dict):
        return value
    ((kind, number),) = value.items()
    if kind == "date":
        return datetime.date(1970, 1, 1) + datetime.timedelta(days=number)
    zone = datetime.timezone.utc if kind == "timestamptz" else None
    start = datetime.datetime(1970, 1, 1, tzinfo=zone)
    return start + datetime.timedelta(microseconds=number)


def call(pl, job, functions, inputs):
    """The LazyFrame of the last step, after calling each step once, in order."""
    results = {}
    for step in job["steps"]:
        name = step["name"]
        given = {}
        for read in step["inputs"]:
            if "value" in read:
                given[read["parameter"]] = argument(read["value"])
            elif "step" in read:
                given[read["parameter"]] = results[read["step"]]
            else:
                given[read["parameter"]] = inputs[read["input"]].frame()
        try:
            result = functions[name](**given)
        except BaseException as error:
            raise Failure("exception", name, error) from None
        if not isinstance(result, pl.LazyFrame):
            returned = type(result).__name__
            raise Failure("not_lazy_frame", name, TypeError(returned))
        results[name] = result
    return name, result


def stream(frame):
    body = io.BytesIO()
    frame.write_ipc_stream(body, compression="uncompressed")
    return body.getvalue()


def run(pl, job, pipes, names, schemas):
    planning = job["mode"] == "plan"
    inputs = {name: Input(pl, pipes, name, schema, planning) for name, schema in schemas.items()}
    step, result = call(pl, job, load(job, names), inputs)
    try:
        schema = result.collect_schema()
        pipes.tell(b"R", stream(pl.DataFrame(schema=schema)))
        if planning:
            plan = sources(result)
            columns = {name: read.planned(plan) for name, read in inputs.items()}
            return {"status": "ok", "columns": columns}
        for frame in result.collect_batches(
            chunk_size=ROWS, maintain_order=True, engine="streaming"
        ):
            if frame.schema != schema:
                raise TypeError(f"the result has {frame.schema}, but its plan has {schema}")
            for part in frame.iter_slices(ROWS):
                pipes.tell(b"R", stream(part))
    except BaseException as error:
        raise Failure("exception", step, error) from None
    return {"status": "ok", "columns": {}}


def main():
    pipes = Pipes()
    for name in ("TMP", "TEMP", "TMPDIR"):
        os.environ[name] = HERE
    for path in sys.argv[1:]:
        site.addsitedir(path)
    job = json.loads(pipes.read()[1])
    bodies = [pipes.read()[1] for _ in job["inputs"]]
    names = Names(job)
    try:
        try:
            import polars as pl
        except BaseException as error:
            raise Failure("no_polars", job["steps"][-1]["name"], error) from None
        schemas = {}
        for name, body in zip(job["inputs"], bodies):
            schemas[name] = pl.read_ipc_stream(io.BytesIO(body), use_pyarrow=False).schema
        report = run(pl, job, pipes, names, schemas)
    except Failure as failure:
        report = failure.report
        report["message"] = names.original(report["message"])
    pipes.tell(b"S", json.dumps(report).encode())
    sys.stdout.flush()
    sys.stderr.flush()
    # Threads of Polars, or of the user, do not keep the child alive.
    os._exit(0)


main()
