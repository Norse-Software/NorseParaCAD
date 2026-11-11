# Security policy

## Supported versions

Norse ParaCAD is in an early alpha. Only the latest release and the current `main` branch get fixes.

| Version | Supported |
|---|---|
| 26.11.1 alpha (the latest release) | yes |
| `main` | yes |

Versions are numbered year.month.number (26.11.1 is the first release of November 2026), with the
word "alpha" while the program is in alpha, so the number tells how old a release is. The About
window and `norseparacad --version` show it.

## Reporting a vulnerability

Please do not open a public issue for a security problem. Use GitHub's private vulnerability
reporting instead: on <https://github.com/Norse-Software/NorseParaCAD> open the **Security** tab and press
**Report a vulnerability**. Only the maintainer sees the report. If that button is not there, open a
public issue that says only that you have a security report, without any details, and ask for a
private way to send it.

Helpful in a report: the version (shown in the About window), what you did, what you expected, what
happened, and a small file that shows it if one is needed.

You can expect an answer within about two weeks. Norse ParaCAD is a hobby project with one maintainer,
so there is no guaranteed fix time, but a confirmed problem is taken seriously and you are
credited in the release notes if you wish.

## What counts

Norse ParaCAD opens files from other people (documents, STEP, DXF and similar) and runs scripts, so these
are of most interest:

- a crafted file that crashes the program, reads or writes files it should not, or runs code;
- a script that gets around the script sandbox (files, network, processes);
- a saved or exported file that leaks information about the machine it was made on.

Bugs in the bundled third-party libraries (OpenCASCADE, Netgen and others) are best reported to
those projects as well.
