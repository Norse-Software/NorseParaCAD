"""Reading a screenshot: a small PNG decoder (8-bit RGB or RGBA, the way grim writes them) and a few
questions to ask of a picture, for the checks that look at the window."""
import struct
import zlib


def load(path):
    d = open(path, "rb").read()
    pos = 8
    idat = b""
    while pos < len(d):
        n, t = struct.unpack(">I4s", d[pos:pos + 8])
        body = d[pos + 8:pos + 8 + n]
        pos += 12 + n
        if t == b"IHDR":
            w, h, bd, ct = struct.unpack(">IIBB", body[:10])
        if t == b"IDAT":
            idat += body
    raw = zlib.decompress(idat)
    bpp = 4 if ct == 6 else 3
    stride = w * bpp
    rows = []
    prev = bytearray(stride)
    i = 0
    for y in range(h):
        f = raw[i]
        i += 1
        line = bytearray(raw[i:i + stride])
        i += stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1:
                line[x] = (line[x] + a) & 255
            elif f == 2:
                line[x] = (line[x] + b) & 255
            elif f == 3:
                line[x] = (line[x] + ((a + b) >> 1)) & 255
            elif f == 4:
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else (b if pb <= pc else c))) & 255
        rows.append(line)
        prev = line
    return w, h, bpp, rows


def mean_colour(img, x0, y0, x1, y1):
    """The average colour of a rectangle, as three numbers."""
    w, h, bpp, rows = img
    tot = [0, 0, 0]
    n = 0
    for y in range(y0, y1):
        r = rows[y]
        for x in range(x0, x1):
            for k in range(3):
                tot[k] += r[x * bpp + k]
            n += 1
    return [t / max(n, 1) for t in tot]


def distance(a, b):
    return max(abs(p - q) for p, q in zip(a, b))
