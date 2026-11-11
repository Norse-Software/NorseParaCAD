#!/usr/bin/env python3
"""Rewrites string fields in the manifest of document files, and nothing else.

A document is a ZIP archive with a JSON member (default `manifest.json`); a plain JSON file (a
macro or a template) is treated as that member on its own. For each file, a top-level field of
the manifest whose value is exactly OLD becomes NEW. In an archive only the manifest member is
rewritten: every other member is copied byte for byte (local header, data, data descriptor and
central directory record), the manifest keeps its name, time, attributes and extra fields, and is
deflated again at a fixed level, so the result is the same on every machine. The text of the
manifest is changed only in the replaced values; its layout stays.

    tools/convert-format-id.py [--member NAME] [--dry-run] --field KEY OLD NEW [--field ...] FILE...
    tools/convert-format-id.py --tracked --field KEY OLD NEW ...    # every tracked file in git

A file without a manifest, or whose fields do not hold any OLD value, is left alone. The exit code
is 1 when a file could not be read or rewritten. Only ZIP archives without ZIP64 are handled.
"""

import argparse
import json
import os
import re
import struct
import subprocess
import sys
import zlib

EOCD_SIG = b"PK\x05\x06"
CDIR_SIG = b"PK\x01\x02"
LOCAL_SIG = b"PK\x03\x04"
LEVEL = 1  # the level the program itself writes JSON members with


class Skip(Exception):
    """The file is not one this script changes."""


def rewrite_text(text, fields):
    """`text` (a JSON object) with the fields replaced, or None when nothing matches."""
    try:
        data = json.loads(text)
    except ValueError as e:
        raise Skip(f"the manifest is not JSON ({e})")
    if not isinstance(data, dict):
        raise Skip("the manifest is not a JSON object")
    out = text
    changed = False
    for key, old, new in fields:
        if data.get(key) != old:
            continue
        pattern = re.compile(
            r'("' + re.escape(key) + r'"\s*:\s*)' + re.escape(json.dumps(old, ensure_ascii=False))
        )
        out, n = pattern.subn(lambda m: m.group(1) + json.dumps(new, ensure_ascii=False), out)
        if n != 1:
            raise Skip(f"the field {key!r} is written {n} times")
        data[key] = new
        changed = True
    if not changed:
        return None
    if json.loads(out) != data:
        raise Skip("the rewritten manifest does not read back as expected")
    return out


def rewrite_zip(raw, member, fields):
    """The archive `raw` with `member` rewritten, or None when nothing matches."""
    end = raw.rfind(EOCD_SIG)
    if end < 0:
        raise Skip("no end of central directory")
    (_, disk, cd_disk, n_disk, n_total, cd_size, cd_off, clen) = struct.unpack(
        "<4sHHHHIIH", raw[end : end + 22]
    )
    if disk or cd_disk or n_disk != n_total or 0xFFFF in (n_total,) or 0xFFFFFFFF in (cd_off, cd_size):
        raise Skip("multi-disk or ZIP64 archive")
    entries = []
    p = cd_off
    for _ in range(n_total):
        if raw[p : p + 4] != CDIR_SIG:
            raise Skip("bad central directory")
        fixed = list(struct.unpack("<4sHHHHHHIIIHHHHHII", raw[p : p + 46]))
        nlen, xlen, mlen = fixed[10], fixed[11], fixed[12]
        name = raw[p + 46 : p + 46 + nlen]
        rest = raw[p + 46 + nlen : p + 46 + nlen + xlen + mlen]
        entries.append({"fixed": fixed, "name": name, "rest": rest, "offset": fixed[16]})
        p += 46 + nlen + xlen + mlen
    order = sorted(entries, key=lambda e: e["offset"])
    for i, e in enumerate(order):
        e["stop"] = order[i + 1]["offset"] if i + 1 < len(order) else cd_off
    target = [e for e in entries if e["name"] == member.encode()]
    if not target:
        raise Skip(f"no member {member}")
    t = target[0]
    lo = t["offset"]
    if raw[lo : lo + 4] != LOCAL_SIG:
        raise Skip("bad local header")
    local = list(struct.unpack("<4sHHHHHIIIHH", raw[lo : lo + 30]))
    method, comp = local[3], t["fixed"][8]
    data = raw[lo + 30 + local[9] + local[10] : lo + 30 + local[9] + local[10] + comp]
    if method == 8:
        text = zlib.decompress(data, -15)
    elif method == 0:
        text = data
    else:
        raise Skip(f"the manifest uses compression method {method}")
    new_text = rewrite_text(text.decode("utf-8"), fields)
    if new_text is None:
        return None
    body = new_text.encode("utf-8")
    crc = zlib.crc32(body) & 0xFFFFFFFF
    if method == 8:
        c = zlib.compressobj(LEVEL, zlib.DEFLATED, -15)
        packed = c.compress(body) + c.flush()
    else:
        packed = body
    flags = local[2] & ~0x0008  # sizes are in the header now: no data descriptor
    local_name_extra = raw[lo + 30 : lo + 30 + local[9] + local[10]]
    new_local = (
        struct.pack(
            "<4sHHHHHIIIHH",
            LOCAL_SIG, local[1], flags, method, local[4], local[5],
            crc, len(packed), len(body), local[9], local[10],
        )
        + local_name_extra
        + packed
    )
    out = bytearray()
    moved = {}
    for e in order:
        moved[id(e)] = len(out)
        if e is t:
            out += new_local
        else:
            out += raw[e["offset"] : e["stop"]]
    new_cd_off = len(out)
    for e in entries:
        f = list(e["fixed"])
        if e is t:
            f[3] = f[3] & ~0x0008
            f[7], f[8], f[9] = crc, len(packed), len(body)
        f[16] = moved[id(e)]
        out += struct.pack("<4sHHHHHHIIIHHHHHII", *f) + e["name"] + e["rest"]
    cd_len = len(out) - new_cd_off
    out += struct.pack("<4sHHHHIIH", EOCD_SIG, 0, 0, n_disk, n_total, cd_len, new_cd_off, clen)
    out += raw[end + 22 : end + 22 + clen]
    return bytes(out)


def convert(path, member, fields, dry_run):
    """True when the file was (or would be) changed."""
    with open(path, "rb") as f:
        raw = f.read()
    if raw.startswith(LOCAL_SIG):
        new = rewrite_zip(raw, member, fields)
    else:
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError:
            raise Skip("neither a ZIP archive nor text")
        new_text = rewrite_text(text, fields)
        new = None if new_text is None else new_text.encode("utf-8")
    if new is None:
        return False
    if not dry_run:
        tmp = f"{path}.part"
        with open(tmp, "wb") as f:
            f.write(new)
        os.replace(tmp, path)
    return True


def tracked_files():
    names = subprocess.run(["git", "ls-files", "-z"], check=True, capture_output=True).stdout
    for n in names.split(b"\0"):
        if not n:
            continue
        path = os.fsdecode(n)
        if not os.path.isfile(path):
            continue
        with open(path, "rb") as f:
            head = f.read(4)
        if head == LOCAL_SIG or path.endswith((".sfmacro", ".sftemplate", ".json")):
            yield path


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--field", nargs=3, action="append", metavar=("KEY", "OLD", "NEW"), required=True)
    ap.add_argument("--member", default="manifest.json")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--tracked", action="store_true", help="every file tracked by git (run from the repository root)")
    ap.add_argument("files", nargs="*")
    a = ap.parse_args()
    files = list(tracked_files()) if a.tracked else a.files
    explicit = not a.tracked
    failed = 0
    changed = 0
    for path in files:
        try:
            if convert(path, a.member, a.field, a.dry_run):
                changed += 1
                print(("would change " if a.dry_run else "changed ") + path)
        except Skip as e:
            if explicit:
                print(f"skipped {path}: {e}", file=sys.stderr)
        except OSError as e:
            failed += 1
            print(f"ERROR {path}: {e}", file=sys.stderr)
    print(f"{changed} file(s) {'to change' if a.dry_run else 'changed'}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
