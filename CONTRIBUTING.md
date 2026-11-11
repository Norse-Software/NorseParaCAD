# Contributing to Norse ParaCAD

Thank you for wanting to help. Norse ParaCAD is maintained by Tux of Valhalla.

## Licence of contributions

Norse ParaCAD is under the MIT licence (see `LICENSE`). By sending a contribution (a pull request, a
patch, a file) you agree that it is licensed under the same MIT licence, and that you have the right
to give it under that licence. Do not send code you copied from a project with a different licence
unless the licence allows it, and say where it came from.

## Before you start

- For anything bigger than a small fix, open an issue first and describe what you want to change.
- Bug reports are most useful with the version, the steps, and a small file that shows the problem.

## Building and checking

See `README.md` for the requirements. In short:

```bash
bash tools/occt.sh     # builds the pinned OpenCASCADE once; takes a long time
bash tools/check.sh    # format, clippy (warnings are errors) and the whole test suite
```

Please keep the machine in mind: run one `cargo` at a time and limit the jobs (`-j2`) on a small
computer, since the geometry kernel and the graphics libraries make the test programs large.

## Rules for the code

- Everything a person reads is in English: the interface, tooltips, comments, documents and tests.
  A test in `crates/sf-guards` checks this.
- No `unsafe` code in the workspace (`unsafe_code = "forbid"`), and no `unwrap` in library code.
- The guard tests in `crates/sf-guards/tests` (names, licences, language, the OpenCASCADE pin) must
  stay green. Fix the text or the code, not the test.
- Every control in the interface has a short tip and a longer one (middle click); new controls follow
  the same pattern.
- Add a test with a change. Where an existing result is reference data (`oracle/`), do not edit the
  data to make a test pass.
- Do not put machine paths, user names or e-mail addresses in files, saved documents or test data.

## Pull requests

Keep a pull request to one topic, with a short description of what changed and why. Run
`bash tools/check.sh` before you send it. The maintainer may ask for changes or decline a change that
does not fit the direction of the project.
