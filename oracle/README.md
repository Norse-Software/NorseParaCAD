# oracle: the reference the Rust code is measured against

The old Python app is frozen and used as a reference. It measures things; the
Rust code must measure the same. What it measured is stored here as fixtures,
and the Rust tests read **only these files**. Running the tests needs nothing
from the old app.

| Path | What it is | Made by |
| --- | --- | --- |
| `examples/` | the 34 example documents, copied from the old app | `export_fixtures.py --refresh` |
| `fixtures/` | what the old app read from each example | `export_fixtures.py` |
| `expressions.json` | 210 expressions and 17 parameter tables, with the old results | `export_expressions.py` |
| `kernel.json` | 61 modelling recipes with what the old kernel measured | `export_kernel.py` |
| `io/`, `io.json` | files the old app wrote (STEP, IGES, BREP) and what it read back | `export_io.py` |
| `mesh.json` | the mesh the old mesher made for each recipe | `export_io.py` |
| `sketch.json` | 52 sketch scenarios (every constraint and shape) and the 77 sketches of the examples, solved by the old solver | `export_sketch.py` |
| `step/`, `step.json` | STEP files with product structure, made here from our own geometry, and the structure the old reader found in each | `export_step_assembly.py` |

## Making the fixtures again

Only needed when a fixture is meant to change (a new recipe, a new example).
This needs the old app, which is not published: a folder whose name ends in
`.old` next to `oracle/` (or the folder named by `OLD_APP`), with its Python
environment (`.venv`) in place. The `export_*.py` scripts are not published
either.

```bash
bash oracle/run.sh oracle/export_fixtures.py --refresh
bash oracle/run.sh oracle/export_expressions.py
bash oracle/run.sh oracle/export_kernel.py
bash oracle/run.sh oracle/export_io.py
bash oracle/run.sh oracle/export_step_assembly.py
bash oracle/run.sh oracle/export_sketch.py
```

`run.sh` clears `LD_LIBRARY_PATH`: when it points at another program's
libraries (the Claude desktop app sets it) they shadow the ones in the Python
environment and OpenCASCADE fails to import.

Fixtures are never edited by hand and never changed to make a Rust test pass.
Every script is deterministic: running it twice gives the same files (STEP and
IGES files differ only in a time stamp in the header, which the tests ignore).

## Rebuilding the old app's Python environment

The old app's `.venv` was deleted on 29 Oct 2026 to save 1.7 GB. To run the `export_*.py` scripts again, recreate it
from the exact versions that were installed then (`$OLD_APP` is the old app's folder):

    python3 -m venv "$OLD_APP/.venv"
    "$OLD_APP/.venv/bin/pip" install -r "$OLD_APP/requirements-frozen-2026-10-29.txt"

(Python 3.12; the Rust tests never need it, they read the frozen files in this folder.)
